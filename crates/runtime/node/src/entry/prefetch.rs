//! A migration target's fetch of a running handoff's rounds from the source, ahead of the
//! restore.
//!
//! Each round names its memory chain (and the disk's chain where the round cut the disk). The
//! target fetches the chain's document whole from the source as its peer, refuses a memory chain
//! not named for the handoff's checkpoint, and has the remote process fill the hydration store
//! with the chain's objects it lacks: the memory's objects in one request, the disk's layers in a
//! request of their own. The source does not hold a registered template's layers: the round names
//! how many of the disk chain's lowest layers they are, and they are not asked of it. The disk's
//! layers are then imported into the delta that the restore will take. Objects the store holds already (an earlier round's generations, the
//! template's) are not fetched again.

use std::time::Duration;

use agentrun_artifact_format::{
    ChainObject, DiskChainDocument, DiskLayer, Frozen, GenerationData, MemoryChainDocument,
    ObjectName,
};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_node_channel::records::peer::{
    MAX_IMPORT_DOCUMENT_BYTES, PeerDocumentFetch, PeerObjectsFetch, SizedDigest,
};
use agentrun_publication::ChainBase;
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::error::{EngineError, RemoteRefusedSnafu, Result};
use crate::subsystems::NamedPeer;

/// What is left of a round's time for its answer to travel, once its memory is placed.
const ANSWER_MARGIN: Duration = Duration::from_secs(1);

/// One round of a running handoff, as its target fetches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoundPrefetch {
    /// The handoff's checkpoint, which the memory chain must name.
    pub artifact: ArtifactId,
    /// The round's memory chain document.
    pub memory_chain: ContentDigest,
    /// The disk's chain document at the round's cut, where the round cut the disk.
    pub rootfs_chain: Option<ContentDigest>,
    /// The layers of that chain that the holders do not hold.
    pub rootfs_base: Option<ChainBase>,
    /// The disk's index in the device layout.
    pub rootfs_drive: Option<u32>,
    /// The peers that hold the round, tried in turn: the source.
    pub holders: Vec<NamedPeer>,
    /// When the fetch gives up, Unix milliseconds.
    pub deadline_unix_millis: u64,
}

/// What the hydration store holds of a round's objects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoundPrefetched {
    /// The round's objects the store holds complete.
    pub objects: u64,
    /// Their bytes.
    pub bytes: u64,
    /// The bytes this fetch brought.
    pub fetched_bytes: u64,
}

impl RoundPrefetched {
    fn add(&mut self, fetched: &agentrun_node_channel::records::peer::PeerFetched) {
        self.objects = self
            .objects
            .saturating_add(u64::try_from(fetched.objects.len()).unwrap_or(u64::MAX));
        self.bytes = self.bytes.saturating_add(fetched.bytes);
        self.fetched_bytes = self.fetched_bytes.saturating_add(fetched.fetched_bytes);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Fetches one round of a running handoff from its holders, in turn, into the hydration
    /// store. A chain not named for the checkpoint is refused at once; any other failure moves on
    /// to the next holder, and the last one's failure is the answer.
    pub fn prefetch_round(&self, prefetch: &RoundPrefetch) -> Result<RoundPrefetched> {
        let core = &self.core;
        core.check_alive()?;
        let holder = format!(
            "{}/{}",
            core.identity.node_id(),
            core.identity.instance().uuid()
        );
        let mut last = None;
        for source in &prefetch.holders {
            match round_from(core, &holder, source, prefetch) {
                Ok((fetched, round)) => {
                    // Within the call: the source stops the guest by how long its rounds take, and
                    // the restore waits for no placement that it finds running.
                    let chain = round.identity();
                    let (document, bytes) = round.into_parts();
                    if let Ok(manifest) = String::from_utf8(bytes.into_vec()) {
                        let left = i64::try_from(prefetch.deadline_unix_millis)
                            .unwrap_or(i64::MAX)
                            .saturating_sub(core.now_ms());
                        let left = Duration::from_millis(u64::try_from(left).unwrap_or(0));
                        crate::entry::round_part::place_within(
                            &self.core,
                            prefetch.artifact,
                            chain,
                            manifest,
                            document,
                            left.saturating_sub(ANSWER_MARGIN),
                        );
                    }
                    return Ok(fetched);
                }
                Err(error @ EngineError::InvalidRequest { .. }) => return Err(error),
                Err(error) => {
                    tracing::info!(
                        artifact = %prefetch.artifact,
                        peer = %source.instance,
                        %error,
                        "a round was not fetched from a holder"
                    );
                    last = Some(error);
                }
            }
        }
        Err(last.unwrap_or_else(|| EngineError::invalid("a round's fetch names no holder")))
    }
}

/// Fetches the round from `source`: answers what the store holds of it, and its memory chain.
fn round_from<D: Driver + 'static>(
    core: &Core<D>,
    holder: &str,
    source: &NamedPeer,
    prefetch: &RoundPrefetch,
) -> Result<(RoundPrefetched, Frozen<MemoryChainDocument>)> {
    let mut fetched = RoundPrefetched::default();
    let bytes = document(core, holder, source, prefetch.memory_chain, prefetch)?;
    let memory = MemoryChainDocument::decode(&bytes)
        .map_err(|error| EngineError::invalid(format!("the round's memory chain: {error}")))?;
    if memory.document().subject != prefetch.artifact {
        return Err(EngineError::invalid(format!(
            "the round's memory chain is not named for checkpoint {}",
            prefetch.artifact
        )));
    }
    objects(
        core,
        holder,
        source,
        prefetch,
        prefetch.memory_chain,
        memory_objects(memory.document()),
        &mut fetched,
    )?;
    if let Some(chain) = prefetch.rootfs_chain {
        let bytes = document(core, holder, source, chain, prefetch)?;
        let disk = DiskChainDocument::decode(&bytes)
            .map_err(|error| EngineError::invalid(format!("the round's disk chain: {error}")))?;
        let above = above_base(disk.document(), prefetch.rootfs_base.as_ref())?;
        let layers = disk_objects(above);
        if layers.len() < above.len() {
            tracing::warn!(
                artifact = %prefetch.artifact,
                %chain,
                layers = above.len(),
                asked = layers.len(),
                "a round's disk has layers that no peer can be asked for by their content"
            );
        }
        objects(core, holder, source, prefetch, chain, layers, &mut fetched)?;
        // Inside the round's call: the stop then never meets a round that still fills the delta.
        if let Some(drive) = prefetch.rootfs_drive {
            let document = disk.into_parts().0;
            crate::entry::round_disk::import_round(core, prefetch.artifact, drive, document);
        }
    }
    Ok((fetched, memory))
}

/// A chain's document, whole from `source`, checked against its name.
fn document<D: Driver + 'static>(
    core: &Core<D>,
    holder: &str,
    source: &NamedPeer,
    digest: ContentDigest,
    prefetch: &RoundPrefetch,
) -> Result<Vec<u8>> {
    let bytes = core
        .remote
        .fetch_peer_document(&PeerDocumentFetch {
            holder: holder.to_owned(),
            source: source.clone(),
            digest: ObjectDigest::from_bytes(*digest.as_bytes()),
            maximum_bytes: MAX_IMPORT_DOCUMENT_BYTES,
            deadline_unix_millis: prefetch.deadline_unix_millis,
        })
        .map_err(|error| Core::<D>::subsystem("remote process", "fetch a round's chain", error))?;
    if ContentDigest::of_bytes(&bytes) != digest {
        return Err(EngineError::invalid(format!(
            "the peer's document is not {digest}"
        )));
    }
    Ok(bytes)
}

fn objects<D: Driver + 'static>(
    core: &Core<D>,
    holder: &str,
    source: &NamedPeer,
    prefetch: &RoundPrefetch,
    chain: ContentDigest,
    objects: Vec<SizedDigest>,
    fetched: &mut RoundPrefetched,
) -> Result<()> {
    if objects.is_empty() {
        return Ok(());
    }
    let asked = objects.len();
    let answer = core
        .remote
        .fetch_peer_objects(&PeerObjectsFetch {
            holder: holder.to_owned(),
            source: source.clone(),
            tenant: prefetch.artifact.tenant(),
            manifest: chain,
            objects,
            deadline_unix_millis: prefetch.deadline_unix_millis,
        })
        .map_err(|error| {
            Core::<D>::subsystem("remote process", "fetch a round's objects", error)
        })?;
    fetched.add(&answer);
    // What came stays in the store: the next holder, or the next round, brings the rest alone.
    if answer.objects.len() < asked {
        return RemoteRefusedSnafu {
            what: format!("a round's fetch of {asked} objects"),
            reason: format!(
                "{} are here: {}",
                answer.objects.len(),
                answer.failure.as_deref().unwrap_or("the peer sent no more")
            ),
            retryable: true,
        }
        .fail();
    }
    Ok(())
}

/// The content-named objects of a memory chain, each once: the VMM state and every
/// generation's bitmaps and data. An assigned object is no peer's to serve by its digest.
pub(crate) fn memory_objects(chain: &MemoryChainDocument) -> Vec<SizedDigest> {
    let mut named = vec![&chain.state];
    for generation in &chain.generations {
        named.push(&generation.owned);
        named.push(&generation.zero);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object } => named.push(object),
            GenerationData::Zfile { object, index, .. } => {
                named.push(object);
                named.push(index);
            }
        }
    }
    sized(
        named
            .into_iter()
            .map(|ChainObject { name, size, .. }| (name, *size)),
    )
}

/// The layers of `chain` above those of `base`, which must be the chain's lowest.
fn above_base<'a>(
    chain: &'a DiskChainDocument,
    base: Option<&ChainBase>,
) -> Result<&'a [DiskLayer]> {
    let Some(base) = base else {
        return Ok(&chain.lowers);
    };
    let count = usize::try_from(base.layers).unwrap_or(usize::MAX);
    match chain.lowers.get(count..) {
        Some(above) if base.is_under(chain) => Ok(above),
        _ => Err(EngineError::invalid(format!(
            "the {count} lowest layers of a round's disk chain of {} are not the image {} of {} bytes",
            chain.lowers.len(),
            base.image,
            base.size
        ))),
    }
}

/// The content-named ones of a disk chain's `layers`, each once.
pub(crate) fn disk_objects(layers: &[DiskLayer]) -> Vec<SizedDigest> {
    sized(layers.iter().map(|layer| (&layer.name, layer.encoded_size)))
}

fn sized<'a>(named: impl Iterator<Item = (&'a ObjectName, u64)>) -> Vec<SizedDigest> {
    let mut objects: Vec<SizedDigest> = Vec::new();
    for (name, size) in named {
        if let ObjectName::Content(digest) = name
            && !objects.iter().any(|object| object.digest == *digest)
        {
            objects.push(SizedDigest {
                digest: *digest,
                size,
            });
        }
    }
    objects
}

#[cfg(test)]
#[path = "prefetch.test.rs"]
mod tests;
