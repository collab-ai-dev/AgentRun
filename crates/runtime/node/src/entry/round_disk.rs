//! A migration target's disk of a running handoff's rounds.
//!
//! Each round that the target fetched is imported, while the guest still runs at the source, into
//! one delta over the image that the lowest layers of the disk's chain are: the first round begins
//! the delta, and each later round adds the layers that it adds to the chain. The restore of the
//! handoff's checkpoint adds the stop's layers and holds the delta as the closure's, so that it
//! waits for no more than what the guest wrote after the last round, and no device serves the disk.
//!
//! The delta is a hint. A round whose chain does not extend it begins another; an import that
//! fails, finds no room or lacks a layer removes it, and the restore decides the disk as it does
//! for any other closure. A delta that no round or restore touched for [`STAGED_MOST`] is swept,
//! and one that a killed process left goes when the next one starts.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use agentrun_artifact_format::DiskChainDocument;
use agentrun_identity::ArtifactId;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::Core;
use crate::entry::disk_settle::whole_in;
use crate::entry::round_part::STAGED_MOST;
use crate::ledger::Need;
use crate::metrics::{METRICS, RoundDiskEnd};
use crate::subsystems::{PublishedDisk, StagedDelta, chain_documents};

/// The deltas that the rounds of inbound handoffs fill, by the handoff's checkpoint.
#[derive(Default)]
pub(crate) struct RoundDisks {
    staged: Mutex<AHashMap<ArtifactId, Slot>>,
}

type Slot = Arc<Mutex<Option<Staged>>>;

/// A delta that the rounds fill.
#[derive(Debug)]
struct Staged {
    delta: StagedDelta,
    /// The last import.
    touched: Instant,
}

impl RoundDisks {
    fn slot(&self, artifact: ArtifactId) -> Slot {
        Arc::clone(self.staged.lock().entry(artifact).or_default())
    }

    /// Takes the slot of `artifact` out: no later round fills it.
    fn take(&self, artifact: ArtifactId) -> Option<Slot> {
        self.staged.lock().remove(&artifact)
    }

    /// Forgets `artifact`'s slot, where it is still `slot`.
    fn forget(&self, artifact: ArtifactId, slot: &Slot) {
        let mut staged = self.staged.lock();
        if (staged.get(&artifact)).is_some_and(|held| Arc::ptr_eq(held, slot)) {
            staged.remove(&artifact);
        }
    }

    /// How many deltas are staged.
    #[cfg(test)]
    pub(crate) fn staged(&self) -> usize {
        let slots = self.staged.lock();
        (slots.values())
            .filter(|slot| slot.lock().is_some())
            .count()
    }
}

/// Imports the layers that a round of the handoff of `artifact` adds to the chain `document` of
/// drive `drive`, beginning a delta where none is staged and the node holds the image of the
/// chain's lowest layers whole.
pub(crate) fn import_round<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    drive: u32,
    document: DiskChainDocument,
) {
    sweep(core);
    let slot = core.round_disks.slot(artifact);
    let mut staged = slot.lock();
    let earlier = staged.take().map(|staged| staged.delta);
    let had = earlier.is_some();
    match import(core, artifact, drive, document, earlier) {
        Ok(Some((_, delta))) => {
            *staged = Some(Staged {
                delta,
                touched: Instant::now(),
            });
        }
        Ok(None) => {}
        Err(why) => {
            tracing::info!(%artifact, why, "a round's disk was not imported: the restore takes the closure's");
            if had {
                METRICS
                    .handoff_disks_total
                    .with(RoundDiskEnd::Dropped)
                    .inc();
            }
        }
    }
    if staged.is_none() {
        core.round_disks.forget(artifact, &slot);
    }
}

/// The delta that the rounds of the handoff of `artifact` staged for drive `drive`, with every
/// layer of the closure's chain `document` in it, and the disk to lay out from it. None where no
/// round staged one, a round still fills it, the chain does not extend it, or a layer above it is
/// not held here.
pub(crate) fn finish<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    drive: u32,
    document: &DiskChainDocument,
) -> Option<(PublishedDisk, StagedDelta)> {
    let slot = core.round_disks.take(artifact)?;
    let staged = match slot.try_lock() {
        Some(mut staged) => staged.take()?.delta,
        None => {
            tracing::info!(%artifact, "a round still imports its disk: the restore takes the closure's");
            METRICS
                .handoff_disks_total
                .with(RoundDiskEnd::Dropped)
                .inc();
            return None;
        }
    };
    let rounds = staged.through();
    let ended = if staged.is_of(drive, document) {
        import(core, artifact, drive, document.clone(), Some(staged))
    } else {
        Err("the closure's chain does not extend the rounds'".to_owned())
    };
    match ended {
        Ok(Some((disk, delta))) => {
            tracing::info!(%artifact, rounds, layers = delta.through(), "the rounds' disk is the closure's");
            METRICS.handoff_disks_total.with(RoundDiskEnd::Used).inc();
            Some((disk, delta))
        }
        ended => {
            let why = ended.err().unwrap_or_default();
            tracing::info!(%artifact, why, "the rounds' disk is dropped: the restore takes the closure's");
            METRICS
                .handoff_disks_total
                .with(RoundDiskEnd::Dropped)
                .inc();
            None
        }
    }
}

/// Imports the layers of `document` that `earlier` does not have into it, or into a new delta
/// where it is none or of another chain. None where the node holds no image to stand on.
fn import<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    drive: u32,
    document: DiskChainDocument,
    earlier: Option<StagedDelta>,
) -> Result<Option<(PublishedDisk, StagedDelta)>, String> {
    let earlier = earlier.filter(|staged| staged.is_of(drive, &document));
    let closure = core.closure_directory(&artifact, None, |shards| {
        chain_documents::template_base(shards, &document).map(|(image, _)| image)
    });
    let base = match &earlier {
        Some(staged) => Some(staged.base()),
        // Of the shard alone that the closure comes in: the disk links its image.
        None => chain_documents::template_base(&[core.data_dir_of(&closure)], &document),
    };
    let Some((image, below)) = base else {
        return Ok(None);
    };
    let from = earlier.as_ref().map_or(below, StagedDelta::through);
    let dirs = core.chain_object_dirs();
    let layers = (document.lowers.iter().enumerate())
        .map(|(index, layer)| {
            let name = layer.name.to_string();
            if index < from {
                return Ok(PathBuf::from(name));
            }
            whole_in(&dirs, &name, layer.encoded_size)
                .ok_or_else(|| format!("layer {name} is not held"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let added = document.lowers.get(from..).unwrap_or_default();
    let need = Need {
        staging: 0,
        output: (added.iter()).fold(0, |sum, layer| sum.saturating_add(layer.layer_size)),
        pins: (added.iter())
            .map(|layer| (layer.name.to_string(), layer.encoded_size))
            .collect(),
    };
    let _charge =
        (core.ledger.background(&closure, &need)).map_err(|refused| refused.to_string())?;
    let disk = PublishedDisk {
        drive,
        document,
        layers,
        base: Some((image, below)),
    };
    let delta = (core.assembly)
        .stage_published(&closure, &disk, earlier)
        .map_err(|error| error.to_string())?;
    Ok(Some((disk, delta)))
}

/// Removes the deltas that no round or restore touched for [`STAGED_MOST`]. One being filled is
/// passed over, and so is an empty slot: the import that just made it forgets it at its end.
pub(crate) fn sweep<D: Driver + 'static>(core: &Core<D>) {
    let slots: Vec<(ArtifactId, Slot)> = (core.round_disks.staged.lock().iter())
        .map(|(artifact, slot)| (*artifact, Arc::clone(slot)))
        .collect();
    for (artifact, slot) in slots {
        let Some(mut staged) = slot.try_lock() else {
            continue;
        };
        let stale = (staged.as_ref()).is_some_and(|it| it.touched.elapsed() >= STAGED_MOST);
        if stale {
            tracing::info!(%artifact, "a rounds' disk that no restore took is swept");
            METRICS
                .handoff_disks_total
                .with(RoundDiskEnd::Dropped)
                .inc();
            *staged = None;
            drop(staged);
            core.round_disks.forget(artifact, &slot);
        }
    }
}

#[cfg(test)]
#[path = "round_disk.test.rs"]
mod tests;
