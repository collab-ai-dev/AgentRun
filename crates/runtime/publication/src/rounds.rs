//! The encode of a running handoff's rounds, and of the stop over them: the `round` and `stop`
//! steps the remote process carries out as the control process orders them.
//!
//! A round is one more generation of a memory chain named for the handoff's checkpoint, over the
//! round before. A booted guest's first round holds every page it wrote since it booted, so it is
//! a seed: each page it did not copy reads as zero. Any other guest's first round lies over the
//! chain its memory stood on when its record of written pages started. A round owns the runs its
//! backend names beside its file; a backend that names none owns the file's data runs, which only
//! a filesystem that shows holes page by page can say. The root's chain at the round's cut is
//! encoded beside it, each sealed delta once. The stop's capture is encoded over the last round:
//! its diff owns the runs its backend names beside it in the round's format, else its file's data
//! runs, as a round's does.
//!
//! Every generation and layer is named by its content, so a step asked again (its remote process
//! restarted meanwhile) encodes the same objects and answers the same chain: the steps keep no
//! record and no job's fence holds them.

use agentrun_artifact_format::VmmIdentity;
use agentrun_chains::round_owned::{ROUND_MEMORY_FILE, read_owned};
use agentrun_identity::{ChainIdentity, ContentDigest, ObjectDigest};
use snafu::ResultExt;

use crate::disk::DiskEncoder;
use crate::encode::encode_local;
use crate::error::{IoSnafu, Result};
use crate::memory::{GenerationOver, encode_over};
use crate::record::{LocalDisk, RoundBase, RoundOrder, StopOrder};
use crate::stop::Stop;
use crate::store::{PublicationStore, RECLAIM_WAIT};

/// A round, encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodedRound {
    /// The memory chain whose newest generation the round is.
    pub memory_chain: ChainIdentity,
    /// The root's chain document at the round's cut, where it was cut and encoded.
    pub rootfs_chain: Option<ContentDigest>,
    /// The layers of that chain that this node does not hold.
    pub rootfs_base: Option<RoundBase>,
}

/// Encodes the round `order` names: its pages as one more generation over its parent, leaving
/// a generation for the stop; and the root's chain at its cut. A root the round cannot encode
/// is fetched whole at the stop: the round's memory stands all the same.
pub fn encode_round(
    store: &PublicationStore,
    order: &RoundOrder,
    producer: &str,
    stop: &Stop,
) -> Result<EncodedRound> {
    let owned = read_owned(&order.dir).context(IoSnafu {
        op: "read the owned runs of",
        path: &order.dir,
    })?;
    let memory = encode_over(
        store,
        &GenerationOver {
            file: &order.dir.join(ROUND_MEMORY_FILE),
            parent: order.parent,
            regions: None,
            vmm: None,
            state: None,
            compression: order.memory_compression,
            subject: order.artifact_id,
            producer,
            reserve: 1,
            owned: owned.as_deref(),
            lineage: order.lineage,
        },
        stop,
    )?;
    let root = order.root.as_ref().and_then(|root| {
        encode_root(store, order, root, producer, stop).unwrap_or_else(|error| {
            tracing::warn!(artifact = %order.artifact_id, round = order.round, %error, "a round's root chain was not encoded");
            None
        })
    });
    Ok(EncodedRound {
        memory_chain: memory.identity(),
        rootfs_chain: root.map(|(chain, _)| chain),
        rootfs_base: root.and_then(|(_, base)| base),
    })
}

/// Encodes the held capture `order` names: its diff as the last generation of the rounds'
/// chain, naming the capture's regions, VMM and state; answers the chain. The diff owns the runs
/// its backend names beside it, as a round's does.
pub fn encode_stop(
    store: &PublicationStore,
    order: &StopOrder,
    producer: &str,
    stop: &Stop,
) -> Result<ChainIdentity> {
    let image = &order.image;
    let owned = read_owned(&order.dir).context(IoSnafu {
        op: "read the owned runs of",
        path: &order.dir,
    })?;
    let encoded = encode_over(
        store,
        &GenerationOver {
            file: &order.dir.join(&image.image),
            parent: Some(order.parent),
            regions: Some(&image.regions),
            vmm: Some(VmmIdentity {
                backend: image.backend.clone(),
                snapshot_format: image.snapshot_format.clone(),
                cpu_template: image.cpu_template.clone(),
            }),
            state: Some(&order.dir.join(&image.state)),
            compression: image.compression,
            subject: order.artifact_id,
            producer,
            reserve: 0,
            owned: owned.as_deref(),
            lineage: false,
        },
        stop,
    )?;
    let chain = encoded.identity();
    tracing::info!(
        artifact = %order.artifact_id,
        %chain,
        generations = encoded.document.generations.len(),
        "a stop is encoded over its rounds"
    );
    Ok(chain)
}

/// The root's chain at a round's cut, and the layers of it that this node does not hold. It is
/// encoded as the stop encodes it, which then finds each delta of the rounds encoded. One met by a
/// reclaim of the store that does not end within [`RECLAIM_WAIT`] is not encoded: the target
/// fetches its disk at the stop.
fn encode_root(
    store: &PublicationStore,
    order: &RoundOrder,
    root: &LocalDisk,
    producer: &str,
    stop: &Stop,
) -> Result<Option<(ContentDigest, Option<RoundBase>)>> {
    // The guest runs while a round is encoded, so a round waits for a reclaim of the store; where
    // that does not end, the next round or the stop encodes the chain.
    let Some(_activity) = store.encoding_within(RECLAIM_WAIT, stop)? else {
        tracing::debug!(artifact = %order.artifact_id, "a round's root chain waits for a reclaim of the store; it is not encoded");
        return Ok(None);
    };
    let encoder = DiskEncoder {
        store,
        compression: root.compression,
        tenant: order.artifact_id.tenant(),
        producer,
        stop,
        // The stop adds the layer that the guest wrote since, while the guest waits.
        reserve: 1,
    };
    let disk = encode_local(encoder, root)?;
    let base = (!disk.referenced.is_empty()).then(|| {
        let mut lowest = disk.document.document().clone();
        lowest.lowers.truncate(disk.referenced.len());
        RoundBase {
            layers: u32::try_from(disk.referenced.len()).unwrap_or(u32::MAX),
            image: ObjectDigest::from_bytes(*lowest.assembly_digest().as_bytes()),
            size: lowest.virtual_size,
        }
    });
    let chain = ContentDigest::from_bytes(*disk.document.identity().as_bytes());
    Ok(Some((chain, base)))
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
