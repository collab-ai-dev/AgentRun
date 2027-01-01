//! What a node holds of the chains a served closure stands on, before it sends anything over them.
//!
//! A guest restored over the remote process's devices writes layers over them, and a capture of
//! it holds only those layers: what goes with a checkpoint of it extends the chains the devices
//! served. Each chain's document is written into the publication store from the closure's record.
//!
//! What is stored at the durable origin names the rest there: a served start exists to leave a
//! template's bytes where they are, and a publication that fetched them would cost more than its
//! own. Of the memory it still holds each bitmap and frame index, which its root bundles.
//!
//! A peer that takes the checkpoint reads all of it from the node that sends it, so for a handoff
//! the node holds every object that a chain names. One the store lacks is linked from the node's
//! other stores where one holds it whole: a closure imported from a peer lies in the store imports
//! install into, and no copy its grants name need ever have reached the origin. Only what no store
//! of the node holds is fetched from the durable origin, by the copy the closure's grants name.

use std::path::PathBuf;

use agentrun_artifact_format::{DiskChainDocument, Frozen, MemoryChainDocument, ObjectName};
use agentrun_identity::{ChainIdentity, ObjectDigest, TenantId, Uuid};
use agentrun_publication::GrantedCopy;
use agentrun_publication::store::{PublicationStore, StoredObject};
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::entry::maintenance::{publication, publication_store};
use crate::error::{EngineError, Result};
use crate::subsystems::{FetchPurpose, RemoteFile, ServedChain, ServedClosure};

/// What becomes of the objects of the chains that a checkpoint lies over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Beneath {
    /// The node holds them and sends them: who takes the checkpoint reads them from it.
    Carried,
    /// The checkpoint names them at the durable origin, where it can.
    Named,
}

/// The chains of a served closure, their documents in the store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct HeldServed {
    /// The memory chain the closure's memory device served.
    pub memory: Option<HeldMemory>,
    /// Each served disk's chain.
    pub disks: Vec<HeldDisk>,
}

/// The memory chain of a served closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldMemory {
    pub chain: ChainIdentity,
    /// The copy the origin holds of each data object, where the store need not hold them.
    pub referenced: Vec<GrantedCopy>,
}

/// The chain of a served closure's disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldDisk {
    pub drive: u32,
    /// Where the store holds the chain's document.
    pub document: PathBuf,
    /// The copy the origin holds of each layer, where the store need not hold them.
    pub referenced: Vec<GrantedCopy>,
}

impl HeldServed {
    /// The chain the disk of `drive` stood on.
    pub fn disk(&self, drive: u32) -> Option<&HeldDisk> {
        self.disks.iter().find(|disk| disk.drive == drive)
    }
}

/// The directory of the store's root under which a hold's fetches land before they are linked.
const FETCHING: &str = "served-fetch";

/// The most missing objects a refused hold names in the log.
const MAX_NAMED: usize = 8;

/// How long a hold waits whatever it fetches: to begin, and for the origin's first bytes.
const HOLD_FLOOR_MS: u64 = 10_000;

/// The least an origin is taken to send in a millisecond: 100 MB/s. A slower one ends the hold,
/// which keeps what arrived for the next.
const HOLD_BYTES_PER_MS: u64 = 100_000;

/// How long a hold waits for `wanted`.
fn hold_bound_ms(wanted: &[StoredObject]) -> u64 {
    let bytes = (wanted.iter()).fold(0u64, |sum, object| sum.saturating_add(object.size));
    HOLD_FLOOR_MS.saturating_add(bytes / HOLD_BYTES_PER_MS)
}

/// Writes the document of every chain `closure` serves into the node's publication store, and
/// holds there what `beneath` asks of each chain. What the store lacks is linked from the node's
/// other stores, and what none of them holds is fetched for `tenant`, as long as its size takes at
/// a slow origin and not after `deadline_unix_ms`. A chain the record states wrongly, or an object
/// the node neither holds nor can fetch, refuses: the node cannot send what lies over the closure.
pub(crate) fn hold_served<D: Driver + 'static>(
    core: &Core<D>,
    closure: &ServedClosure,
    beneath: Beneath,
    tenant: TenantId,
    deadline_unix_ms: u64,
) -> Result<HeldServed> {
    let store = publication_store(&core.settings)?;
    let named = |objects: &[StoredObject]| match beneath {
        Beneath::Named => copies_of(closure, objects),
        Beneath::Carried => None,
    };
    let mut wanted: Vec<StoredObject> = Vec::new();
    let mut held = HeldServed::default();
    if let Some(chain) = &closure.memory {
        let document = memory_document(&store, chain)?;
        let referenced = agentrun_publication::memory::stays_whole_below(&document)
            .then(|| named(&agentrun_publication::memory::data_objects(&document)))
            .flatten();
        wanted.extend(match &referenced {
            Some(_) => agentrun_publication::memory::bitmaps_and_indexes(&document),
            None => agentrun_publication::memory::document_objects(&document),
        });
        held.memory = Some(HeldMemory {
            chain: document.identity(),
            referenced: referenced.unwrap_or_default(),
        });
    }
    for disk in &closure.disks {
        let (path, document) = disk_document(&store, &disk.chain)?;
        let layers = layers_of(&document);
        let referenced = agentrun_publication::disk::stays_whole_below(&document)
            .then(|| named(&layers))
            .flatten();
        if referenced.is_none() {
            wanted.extend(layers);
        }
        held.disks.push(HeldDisk {
            drive: disk.drive,
            document: path,
            referenced: referenced.unwrap_or_default(),
        });
    }
    hold(core, &store, closure, wanted, tenant, deadline_unix_ms)?;
    Ok(held)
}

/// Holds `lost` in the node's publication store: objects of the chains that the checkpoint in
/// `directory` lies over, which its publication named and the origin holds no copy of.
pub(crate) fn hold_lost<D: Driver + 'static>(
    core: &Core<D>,
    directory: &str,
    lost: &[GrantedCopy],
    tenant: TenantId,
) -> Result<()> {
    let closure = served_by::<D>(directory)?.ok_or_else(|| {
        unavailable(format!(
            "{directory} no longer says what the checkpoint lies over"
        ))
    })?;
    let store = publication_store(&core.settings)?;
    let mut named = Vec::new();
    if let Some(chain) = &closure.memory {
        let document = memory_document(&store, chain)?;
        named.extend(agentrun_publication::memory::data_objects(&document));
    }
    for disk in &closure.disks {
        named.extend(layers_of(&disk_document(&store, &disk.chain)?.1));
    }
    let wanted = lost
        .iter()
        .map(|copy| {
            let of = named.iter().find(|object| object.name == copy.name);
            of.cloned().ok_or_else(|| {
                unavailable(format!(
                    "no chain beneath the checkpoint names {}",
                    copy.name
                ))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    hold(core, &store, &closure, wanted, tenant, u64::MAX)
}

/// The copy that `closure` grants of each of `objects`; none where it grants none of one.
fn copies_of(closure: &ServedClosure, objects: &[StoredObject]) -> Option<Vec<GrantedCopy>> {
    let copy_of = |object: &StoredObject| {
        let blob = object.name.to_string();
        let grant = closure.grants.iter().find(|grant| grant.blob == blob)?;
        Some(GrantedCopy {
            name: object.name,
            copy: grant.copy,
        })
    };
    objects.iter().map(copy_of).collect()
}

/// Holds each of `wanted` that the store lacks.
fn hold<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    closure: &ServedClosure,
    objects: Vec<StoredObject>,
    tenant: TenantId,
    deadline_unix_ms: u64,
) -> Result<()> {
    let mut wanted: Vec<StoredObject> = Vec::new();
    for object in objects {
        if !store.holds(&object.name, object.size)
            && !wanted.iter().any(|held| held.name == object.name)
        {
            wanted.push(object);
        }
    }
    link_held(core, store, &mut wanted);
    if wanted.is_empty() {
        return Ok(());
    }
    let now = u64::try_from(core.now_ms()).unwrap_or(0);
    let deadline = now
        .saturating_add(hold_bound_ms(&wanted))
        .min(deadline_unix_ms);
    fetch_into(core, store, closure, &wanted, tenant, deadline)
}

/// What the checkpoint in `directory` was served from; none where it lies over no served closure.
pub(crate) fn served_by<D: Driver + 'static>(directory: &str) -> Result<Option<ServedClosure>> {
    ServedClosure::read(std::path::Path::new(directory)).map_err(|error| {
        Core::<D>::subsystem("assembly", "read a checkpoint's served record", error)
    })
}

/// The copies the origin holds of what the checkpoint in `directory` lies over, as the closure
/// it was restored from grants them; none where it lies over no served closure. A peer serves
/// only objects named by their content, so what a handoff sends over such a closure names these
/// for the rest.
pub(crate) fn granted_copies<D: Driver + 'static>(directory: &str) -> Result<Vec<GrantedCopy>> {
    Ok(served_by::<D>(directory)?
        .iter()
        .flat_map(|closure| closure.grants.iter())
        .filter_map(|grant| {
            Some(GrantedCopy {
                name: ObjectName::parse(&grant.blob).ok()?,
                copy: grant.copy,
            })
        })
        .collect())
}

/// Writes the memory chain's document into the store from the record, and answers it.
fn memory_document(
    store: &PublicationStore,
    chain: &ServedChain,
) -> Result<Frozen<MemoryChainDocument>> {
    let document = MemoryChainDocument::decode(chain.manifest.as_bytes()).map_err(|error| {
        unavailable(format!(
            "the served memory chain {} does not decode: {error}",
            chain.document
        ))
    })?;
    let identity = document.identity();
    if *identity.as_bytes() != *chain.document.as_bytes() {
        return Err(unavailable(format!(
            "the served memory chain's record names {} and holds another document",
            chain.document
        )));
    }
    store
        .write_object(
            &ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes())),
            document.bytes(),
        )
        .map_err(publication("write a served memory chain's document"))?;
    Ok(document)
}

/// Writes a disk chain's document into the store from the record; answers where the store
/// holds it, and the document.
fn disk_document(
    store: &PublicationStore,
    chain: &ServedChain,
) -> Result<(PathBuf, Frozen<DiskChainDocument>)> {
    let document = DiskChainDocument::decode(chain.manifest.as_bytes()).map_err(|error| {
        unavailable(format!(
            "the served disk chain {} does not decode: {error}",
            chain.document
        ))
    })?;
    let name = ObjectName::Content(ObjectDigest::from_bytes(*document.identity().as_bytes()));
    store
        .write_object(&name, document.bytes())
        .map_err(publication("write a served disk chain's document"))?;
    Ok((store.object_path(&name), document))
}

/// Each layer of the chain of `document`.
fn layers_of(document: &DiskChainDocument) -> Vec<StoredObject> {
    let layers = document.lowers.iter();
    layers
        .map(|layer| StoredObject {
            name: layer.name,
            size: layer.encoded_size,
            media_type: layer.media_type.clone(),
        })
        .collect()
}

/// Links into the store each of `wanted` another store of the node holds whole, and leaves the
/// rest in `wanted`: an object that went before it was linked is fetched as one never held.
fn link_held<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    wanted: &mut Vec<StoredObject>,
) {
    if wanted.is_empty() {
        return;
    }
    let dirs = core.chain_object_dirs();
    wanted.retain(|object| {
        let name = object.name.to_string();
        let linked = dirs
            .iter()
            .map(|dir| dir.join(&name))
            .filter(|path| {
                std::fs::symlink_metadata(path)
                    .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
            })
            .any(|path| {
                store
                    .link_object(&object.name, &path, object.size)
                    .inspect_err(|error| {
                        tracing::debug!(%name, %error, "an object the node holds was not linked");
                    })
                    .is_ok()
            });
        !linked
    });
}

/// Fetches `wanted` from the durable origin into the store, each by the copy the closure grants
/// it, and links each into place. A fetch that ends early keeps the objects that had arrived, so
/// the next one fetches only the rest.
fn fetch_into<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    closure: &ServedClosure,
    wanted: &[StoredObject],
    tenant: TenantId,
    deadline_unix_ms: u64,
) -> Result<()> {
    let dir = store.root().join(FETCHING).join(Uuid::now_v7().to_string());
    std::fs::create_dir_all(&dir).map_err(|error| EngineError::Io {
        what: "make a served closure's fetch directory",
        path: dir.clone(),
        error,
        location: snafu::location!(),
    })?;
    let files: Vec<RemoteFile> = wanted
        .iter()
        .map(|object| RemoteFile {
            digest: crate::entry::remote::granted_key(&closure.grants, object.name),
            size: object.size,
            name: object.name.to_string(),
            source: closure.holder_source(),
        })
        .collect();
    let fetched = core
        .remote
        .fetch(
            &files,
            &dir,
            deadline_unix_ms,
            Some(tenant),
            &FetchPurpose::start_waits(),
        )
        .map_err(|error| {
            Core::<D>::subsystem(
                "remote process",
                "fetch the objects a served closure stands on",
                error,
            )
        });
    let mut arrived = 0;
    let mut linked = Ok(());
    for object in wanted {
        let path = dir.join(object.name.to_string());
        let stands = std::fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.is_file() && meta.len() == object.size);
        if fetched.is_err() && !stands {
            continue;
        }
        match store.link_object(&object.name, &path, object.size) {
            Ok(_) => arrived += 1,
            Err(error) => {
                linked = Err(publication("link a served closure's object")(error));
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let fetched = fetched.and_then(|bytes| linked.map(|()| bytes));
    let bytes = fetched.inspect_err(|_| {
        // Which object: the refusal says only that one is missing.
        let names: Vec<String> = wanted
            .iter()
            .take(MAX_NAMED)
            .map(|object| object.name.to_string())
            .collect();
        tracing::warn!(
            objects = wanted.len(),
            arrived,
            ?names,
            "objects a served closure stands on are in no store of the node and were not fetched"
        );
    })?;
    tracing::info!(
        objects = wanted.len(),
        bytes,
        "what a checkpoint over a served closure sends of it was fetched"
    );
    Ok(())
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

#[cfg(test)]
#[path = "served_hold.test.rs"]
mod tests;
