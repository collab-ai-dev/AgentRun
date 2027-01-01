//! A migration target's part of a running handoff's rounds.
//!
//! Each round the target fetched is placed, while the guest still runs at the source, into a
//! layer in the part store's staging over the flat memory image the node holds of the chain's
//! oldest generations: the first round placed makes the layer and places every generation above
//! the image; each later round places the generations it adds. The restore of the handoff's
//! checkpoint places the stop's generation, seals the layer as the filled part of the checkpoint's
//! chain and installs it, then plans its memory: the image with the part over it, mapped with no
//! device. The restore waits at most [`FINISH_WAIT`] for a placement still running.
//!
//! A placement that fails, finds no room, or whose image the node no longer offers removes the
//! layer, and the restore takes the checkpoint's own memory; a later round starts a layer again.
//! A layer no round or restore touched for [`STAGED_MOST`] is swept.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{MemoryChainDocument, PAGE_SIZE};
use agentrun_identity::{ArtifactId, ChainIdentity};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenJob, IntoLayer, LayerSteps, Onto};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::Core;
use crate::entry::flat_build::NoEnd;
use crate::flat::{GenerationNames, ImageId, PartStore};
use crate::ledger::Need;

/// How long a restore waits for a round still being placed before it takes the checkpoint's own
/// memory.
pub(crate) const FINISH_WAIT: Duration = Duration::from_secs(1);

/// How long a layer no round or restore touched stays staged.
pub(crate) const STAGED_MOST: Duration = Duration::from_secs(10 * 60);

/// The layers the rounds of inbound handoffs fill, by the handoff's checkpoint.
#[derive(Default)]
pub(crate) struct RoundParts {
    staged: Mutex<AHashMap<ArtifactId, Slot>>,
}

type Slot = Arc<Mutex<Option<Staged>>>;

/// A layer the rounds fill.
#[derive(Debug)]
struct Staged {
    /// The layer, in the part store's staging.
    path: PathBuf,
    /// The image it lies over.
    image: ImageId,
    /// The part's first generation: the first the image does not hold.
    first: u32,
    /// The newest generation placed.
    placed: u32,
    /// The last placement.
    touched: Instant,
}

impl RoundParts {
    fn slot(&self, artifact: ArtifactId) -> Slot {
        Arc::clone(self.staged.lock().entry(artifact).or_default())
    }

    fn existing(&self, artifact: ArtifactId) -> Option<Slot> {
        self.staged.lock().get(&artifact).cloned()
    }

    /// Forgets `artifact`'s slot, where it is still `slot`.
    fn forget(&self, artifact: ArtifactId, slot: &Slot) {
        let mut staged = self.staged.lock();
        if staged
            .get(&artifact)
            .is_some_and(|held| Arc::ptr_eq(held, slot))
        {
            staged.remove(&artifact);
        }
    }

    /// How many layers are staged.
    #[cfg(test)]
    pub(crate) fn staged(&self) -> usize {
        self.staged
            .lock()
            .values()
            .filter(|slot| slot.lock().is_some())
            .count()
    }
}

/// Places, on a thread of its own, what the round of `artifact` whose memory chain `chain` is
/// `document` (its canonical text `manifest`) adds: the round's call answers when its fetch ends.
pub(crate) fn place_within<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    artifact: ArtifactId,
    chain: ChainIdentity,
    manifest: String,
    document: MemoryChainDocument,
    within: Duration,
) {
    if !lays_round_parts(core) {
        return;
    }
    let core = Arc::clone(core);
    let (done, placed) = std::sync::mpsc::channel::<()>();
    let spawned = std::thread::Builder::new()
        .name("round-part".to_owned())
        .spawn(move || {
            place_round(&core, artifact, chain, &manifest, &document);
            drop(done);
        });
    match spawned {
        // Nothing is sent: the channel closes as the placement ends.
        Ok(_) => {
            if placed.recv_timeout(within) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                tracing::info!(%artifact, "a round is answered while its memory is still placed");
            }
        }
        Err(error) => tracing::warn!(%artifact, %error, "a round's placement did not start"),
    }
}

/// Places what the round of `artifact` whose memory chain is `document` adds into the layer the
/// handoff's rounds fill, making it where none is staged.
pub(crate) fn place_round<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    chain: ChainIdentity,
    manifest: &str,
    document: &MemoryChainDocument,
) {
    sweep(core);
    if !lays_round_parts(core) {
        return;
    }
    let slot = core.round_parts.slot(artifact);
    let mut staged = slot.lock();
    let round = Chain {
        artifact,
        chain,
        manifest,
        document,
    };
    if let Err(why) = place(core, &round, &mut staged, false) {
        tracing::info!(%artifact, why, "a round was not placed into a part: its layer is removed");
    }
    if staged.is_none() {
        core.round_parts.forget(artifact, &slot);
    }
}

/// Before the restore of `artifact`'s checkpoint plans its memory, whose chain is `chain`: places
/// the generations the rounds did not (the stop's), seals the layer and installs it as the filled
/// part of `chain`, which the plan then lays over the image. Nothing where no layer is staged; a
/// placement still running after [`FINISH_WAIT`] is left to its end and its layer to the sweep.
pub(crate) fn finish<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    chain: ChainIdentity,
) {
    let Some(slot) = core.round_parts.existing(artifact) else {
        return;
    };
    let Some(mut staged) = slot.try_lock_for(FINISH_WAIT) else {
        tracing::info!(%artifact, "a round is still being placed: the restore takes the checkpoint's memory");
        return;
    };
    // Only a layer the rounds started is sealed here: a whole placement would hold the restore.
    if staged.is_none() {
        drop(staged);
        core.round_parts.forget(artifact, &slot);
        return;
    }
    let ended = match core.chain_document(chain) {
        Some(held) => {
            let restored = Chain {
                artifact,
                chain,
                manifest: &held.manifest,
                document: &held.document,
            };
            place(core, &restored, &mut staged, true).and_then(|()| {
                let Some(sealed) = staged.take() else {
                    return Ok(());
                };
                core.parts
                    .install(&sealed.path, chain, sealed.first, sealed.placed)
                    .map(|part| {
                        tracing::info!(%artifact, %chain, first = part.first, last = part.last, "the rounds' part is sealed and installed");
                    })
                    .map_err(|error| {
                        let _ = std::fs::remove_file(&sealed.path);
                        format!("the part was not installed: {error}")
                    })
            })
        }
        None => Err("the node holds no document of the checkpoint's chain".to_owned()),
    };
    if let Err(why) = ended {
        tracing::info!(%artifact, why, "the rounds' part is removed: the restore takes the checkpoint's memory");
    }
    if let Some(left) = staged.take() {
        let _ = std::fs::remove_file(&left.path);
    }
    drop(staged);
    core.round_parts.forget(artifact, &slot);
}

/// Removes the layers no round or restore touched for [`STAGED_MOST`]. A slot being placed is
/// passed over, and so is an empty one: a placement that just made it forgets it at its end.
pub(crate) fn sweep<D: Driver + 'static>(core: &Core<D>) {
    let slots: Vec<(ArtifactId, Slot)> = core
        .round_parts
        .staged
        .lock()
        .iter()
        .map(|(artifact, slot)| (*artifact, Arc::clone(slot)))
        .collect();
    for (artifact, slot) in slots {
        let Some(mut staged) = slot.try_lock() else {
            continue;
        };
        if !staged
            .as_ref()
            .is_some_and(|staged| staged.touched.elapsed() >= STAGED_MOST)
        {
            continue;
        }
        if let Some(stale) = staged.take() {
            tracing::info!(%artifact, "a rounds' part no restore took is swept");
            let _ = std::fs::remove_file(&stale.path);
        }
        drop(staged);
        core.round_parts.forget(artifact, &slot);
    }
}

/// A chain a step places, of the handoff of `artifact`.
struct Chain<'a> {
    artifact: ArtifactId,
    chain: ChainIdentity,
    /// The document's canonical text.
    manifest: &'a str,
    document: &'a MemoryChainDocument,
}

/// The node lays parts over flat memory images, offers images, and its remote process flattens.
fn lays_round_parts<D: Driver + 'static>(core: &Core<D>) -> bool {
    core.assembly.lays_parts() && core.flat.offers_any() && core.remote.flattens()
}

/// One step: the generations of `placing` above what `staged` placed, into its layer, made
/// where none is staged; `seal` seals the layer. An error removes the layer and leaves `staged`
/// empty; no image under the chain leaves it so, with no error.
fn place<D: Driver + 'static>(
    core: &Core<D>,
    placing: &Chain<'_>,
    staged: &mut Option<Staged>,
    seal: bool,
) -> Result<(), String> {
    let document = placing.document;
    let generations = GenerationNames::of_chain(document);
    // The restore of the handoff's checkpoint maps only an image from the data directory that the
    // checkpoint comes in, and links a part from there.
    let closure = core.closure_directory(&placing.artifact, None, |_| {
        core.flat.offer(&generations).map(|offer| offer.image)
    });
    let offer = core
        .flat
        .root_for(&closure)
        .and_then(|root| core.flat.offer_in(&generations, root));
    let held = offer.as_ref().map_or(0, |offer| offer.generations);
    let mut layer = match staged.take() {
        Some(layer)
            if offer.as_ref().is_some_and(|offer| offer.id == layer.image)
                && u32::try_from(held).ok() == Some(layer.first) =>
        {
            layer
        }
        Some(layer) => {
            let _ = std::fs::remove_file(&layer.path);
            return Err("the image under the layer is no longer offered".to_owned());
        }
        None => {
            let (Some(offer), Some((first, _))) =
                (offer, crate::engine::part_after(held, generations.len()))
            else {
                return Ok(());
            };
            let path = PartStore::stage_in(core.parts.root_for(&closure));
            let size = document.total_pages().saturating_mul(PAGE_SIZE);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
            }
            crate::entry::flat_build::empty_layer(&path, size)
                .map_err(|error| format!("the layer was not made: {error}"))?;
            Staged {
                path,
                image: offer.id,
                first,
                placed: first.saturating_sub(1),
                touched: Instant::now(),
            }
        }
    };
    let from = if layer.placed < layer.first {
        layer.first
    } else {
        layer.placed.saturating_add(1)
    };
    let Some(last) = u32::try_from(generations.len())
        .ok()
        .and_then(|n| n.checked_sub(1))
    else {
        let _ = std::fs::remove_file(&layer.path);
        return Err("a chain of no generation".to_owned());
    };
    if from > last {
        if seal {
            let _ = std::fs::remove_file(&layer.path);
            return Err("the restore's chain adds no generation to seal".to_owned());
        }
        *staged = Some(layer);
        return Ok(());
    }
    match run_step(core, placing, &layer, from..=last, seal) {
        Ok(()) => {
            layer.placed = last;
            layer.touched = Instant::now();
            *staged = Some(layer);
            Ok(())
        }
        Err(why) => {
            if why.is_over() {
                let _ = std::fs::remove_file(&layer.path);
            }
            Err(why.to_string())
        }
    }
}

/// Has the remote process place generations `placing` of `of` into `layer`, charged to the
/// maintenance ledger, its chain's objects pinned.
fn run_step<D: Driver + 'static>(
    core: &Core<D>,
    of: &Chain<'_>,
    layer: &Staged,
    placing: std::ops::RangeInclusive<u32>,
    seal: bool,
) -> Result<(), NoEnd> {
    let (artifact, document) = (of.artifact, of.document);
    let root = core.parts.root_for(&layer.path).to_path_buf();
    let marks = core.settings.disk_watermarks;
    let output = document
        .generations
        .iter()
        .skip(*placing.start() as usize)
        .take(placing.clone().count())
        .map(|generation| generation.data_pages().saturating_mul(PAGE_SIZE))
        .fold(0u64, u64::saturating_add);
    let need = Need {
        staging: 0,
        output,
        pins: crate::entry::flat_build::chain_objects(document)
            .into_iter()
            .map(|object| (object.name.to_string(), object.size))
            .collect(),
    };
    let _charge = core
        .ledger
        .background(&root, &need)
        .map_err(|refused| NoEnd::Over(format!("no room: {refused}")))?;
    let job = FlattenJob {
        version: RecordVersion::CURRENT,
        key: crate::entry::flat_build::job_key(&layer.path),
        manifest: of.manifest.to_owned(),
        source: "node".to_owned(),
        tenant_id: artifact.tenant(),
        grants: Vec::new(),
        roots: core.chain_object_dirs(),
        chunks: false,
        output: layer.path.clone(),
        onto: Some(Onto {
            generations: placing.collect(),
        }),
        keep_writable: !seal,
        into: Some(IntoLayer {
            payload: layer.path.clone(),
            chain: of.chain.to_string(),
            steps: Some(LayerSteps {
                first: layer.first,
                seal,
            }),
        }),
    };
    let stopping = || core.check_alive().is_err();
    match crate::entry::flat_build::flatten_watched(core, &job, &root, marks, &stopping) {
        Ok(FlattenEnd::Flattened { .. }) => Ok(()),
        Ok(FlattenEnd::Failed { reason, .. }) => Err(NoEnd::Over(reason)),
        Ok(FlattenEnd::Cancelled) => Err(NoEnd::Over("cancelled".to_owned())),
        Err(no_end) => Err(no_end),
    }
}

#[cfg(test)]
#[path = "round_part.test.rs"]
mod tests;
