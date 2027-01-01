//! The settling of served disks: a background pass that lays out, into its closure, each disk
//! the remote process serves once the node holds every layer of it, so the next restore of the
//! closure opens the laid-out disk instead of a device.
//!
//! - **What is settled.** The pushed startup checkpoints held here that have disk chains, those
//!   whose distribution asks a flat disk first, in push order; then the closures restores
//!   fetched with served disks, in the order they were noted. A settle reads only what the node
//!   holds, so a closure a restore read under grants is noted too. A pushed checkpoint whose
//!   closure the node does not hold yet has it fetched first, with every disk left served, as a
//!   restore that allows only served roots would, with no grant.
//! - **When.** Once every layer of the disk is whole in the node's stores (the publication
//!   store or the hydration store), and the closure's lock is free. Nothing is fetched for a
//!   disk. It is laid out over the image of its template: where the decoded store holds none and
//!   the root names the template's layers, they are decoded there first, once for every
//!   checkpoint over them. Where the root names none, holes stand under every layer.
//! - **How.** Under the closure's own lock (the one a restore's fetch of the closure takes) and
//!   a background charge of the maintenance ledger (the decoded bytes of the layers above the
//!   base its output, the layers pinned): the disk is laid out as a fetch lays one out (its
//!   delta in the closure's hold, its name linked last), then the closure's settled record keeps
//!   its served entry, then the served record drops it, each staged and renamed. A start that
//!   read the served record before opens the device bare: a held chain is laid out over a device
//!   only where it stands on one. Only a fetched closure is settled; one the node built keeps its
//!   disks as its capture laid them out.
//! - **Failure.** A lay-out that fails is logged and tried again 30 s later; one the ledger has
//!   no room for is tried at the next pass. The disk stays served meanwhile.
//! - **Eviction.** The disk guard's last step takes laid-out disks back under pressure, found by
//!   their settled records, so a restart forgets none: the served record names them again, the
//!   hold lets the delta go, and the image's name becomes a hole, as a fetch leaves it.
//!
//! A pushed checkpoint whose disks are all laid out is settled for its flat disk, and its disk
//! chains make no hydration job.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_identity::{ArtifactId, OperationId};
use agentrun_publication::ChainBase;
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

use crate::engine::{Core, Engine};
use crate::entry::create::load_checkpoint;
use crate::entry::decoded;
use crate::entry::hydration::DistributionLevel;
use crate::entry::remote::{RemoteCheckpoint, RemoteDisk};
use crate::error::{EngineError, Result};
use crate::ledger::Need;
use crate::subsystems::{PublishedDisk, ServedClosure, chain_documents};

/// The file of a fetched closure that keeps the served entries of the disks a settle laid out of
/// it: the disk guard serves them again from it. Not JSON by name, so a closure's files never
/// take it for a manifest.
pub(crate) const SETTLED_DISKS: &str = "served.settled";

/// How often the closures that left the node are forgotten.
const FORGET_EVERY: Duration = Duration::from_secs(600);

/// How long a settle that failed waits before it is tried again.
pub const SETTLE_RETRY: Duration = Duration::from_secs(30);

/// How long a settle's fetch of a pushed checkpoint's closure may take.
pub const SETTLE_FETCH_BUDGET: Duration = Duration::from_secs(60);

/// What a settle knows of a closure: the descriptor a restore fetched it by (or a pushed
/// checkpoint's, which fetches it), and its chained disks, whose told bases a lay-out takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownClosure {
    /// The checkpoint's descriptor, as a restore of it would fetch it.
    pub remote: RemoteCheckpoint,
    /// Its chained disks.
    pub disks: Vec<RemoteDisk>,
}

impl KnownClosure {
    /// The directory that the closure is laid out in, or comes in: see
    /// [`Core::closure_directory`]. A restore finds the memory image that it maps first.
    pub(crate) fn directory<D: Driver + 'static>(&self, core: &Core<D>) -> PathBuf {
        let template = (self.disks.iter())
            .find_map(|disk| disk.base)
            .map(|base| chain_documents::decoded_name(base.image.as_bytes()));
        core.closure_directory(&self.remote.artifact_id, template.as_deref(), |shards| {
            crate::entry::remote::memory_image(core, &self.remote).or_else(|| {
                (self.disks.iter())
                    .filter_map(|disk| DiskChainDocument::decode(&disk.document).ok())
                    .find_map(|document| chain_documents::template_base(shards, &document))
                    .map(|(image, _)| image)
            })
        })
    }
}

/// The closures that restores fetched with served disks. A closure stays while the node holds it,
/// laid out or not: the disk guard may serve its disks again, and a settle then lays them out anew.
#[derive(Debug, Default)]
pub(crate) struct Noted {
    /// In the order they were noted.
    order: BTreeMap<u64, Arc<KnownClosure>>,
    places: AHashMap<ArtifactId, u64>,
    next: u64,
}

impl Noted {
    /// Notes `known` as the newest, in the place of what was noted of its artifact.
    fn note(&mut self, known: KnownClosure) {
        let artifact = known.remote.artifact_id;
        self.forget(artifact);
        self.places.insert(artifact, self.next);
        self.order.insert(self.next, Arc::new(known));
        self.next += 1;
    }

    fn contains(&self, artifact: ArtifactId) -> bool {
        self.places.contains_key(&artifact)
    }

    fn forget(&mut self, artifact: ArtifactId) {
        if let Some(place) = self.places.remove(&artifact) {
            self.order.remove(&place);
        }
    }

    /// Forgets what was noted before `until` of the artifacts that are not `held`.
    fn keep(&mut self, held: &AHashSet<ArtifactId>, until: u64) {
        let gone = |(place, known): (&u64, &Arc<KnownClosure>)| {
            let artifact = known.remote.artifact_id;
            (*place < until && !held.contains(&artifact)).then_some(artifact)
        };
        let gone: Vec<ArtifactId> = self.order.iter().filter_map(gone).collect();
        for artifact in gone {
            self.forget(artifact);
        }
    }

    #[cfg(test)]
    fn clear(&mut self) {
        self.order.clear();
        self.places.clear();
    }
}

/// The node's settling of served disks: the closures' locks, the noted closures, and what was
/// laid out.
#[derive(Debug, Default)]
pub(crate) struct DiskSettling {
    /// The closures whose fetch or lay-out runs, each with whether the node holds it by now.
    busy: Mutex<AHashMap<ArtifactId, bool>>,
    freed: Condvar,
    /// The closures restores fetched with served disks.
    noted: Mutex<Noted>,
    /// When the closures that left the node were forgotten last.
    forgot: Mutex<Option<Instant>>,
    /// Each closure whose last settle failed, until when it waits.
    retry: Mutex<AHashMap<ArtifactId, Instant>>,
    /// The closures held here that serve no disk any more, or that a settle leaves alone (the
    /// node built them).
    laid: Mutex<AHashSet<ArtifactId>>,
}

/// A closure's lock, until dropped.
#[derive(Debug)]
pub(crate) struct ClosureLock<'a> {
    settling: &'a DiskSettling,
    artifact: ArtifactId,
}

impl ClosureLock<'_> {
    /// The node holds the closure from here on, and only its disks are laid out under this lock:
    /// a restore that waits for the closure waits no longer.
    fn is_held(&self) {
        if let Some(held) = self.settling.busy.lock().get_mut(&self.artifact) {
            *held = true;
        }
        self.settling.freed.notify_all();
    }
}

/// How a wait for a closure ended.
#[derive(Debug)]
pub(crate) enum ClosureWait<'a> {
    /// Its lock is the caller's.
    Locked(ClosureLock<'a>),
    /// The node holds the closure; whoever has its lock lays its disks out.
    Held,
    /// The deadline passed.
    Late,
}

impl Drop for ClosureLock<'_> {
    fn drop(&mut self) {
        self.settling.busy.lock().remove(&self.artifact);
        self.settling.freed.notify_all();
    }
}

impl DiskSettling {
    /// Takes the lock of `artifact`'s closure, waiting until `deadline` for it, or until its
    /// holder has the closure on the node: a restore needs the closure, and not its disks laid
    /// out, which takes as long as the decode of their layers.
    pub(crate) fn wait(&self, artifact: ArtifactId, deadline: Instant) -> ClosureWait<'_> {
        let mut busy = self.busy.lock();
        while let Some(held) = busy.get(&artifact) {
            if *held {
                return ClosureWait::Held;
            }
            if self.freed.wait_until(&mut busy, deadline).timed_out()
                && busy.get(&artifact) == Some(&false)
            {
                return ClosureWait::Late;
            }
        }
        busy.insert(artifact, false);
        ClosureWait::Locked(ClosureLock {
            settling: self,
            artifact,
        })
    }

    /// Takes the lock of `artifact`'s closure where it is free.
    pub(crate) fn try_lock(&self, artifact: ArtifactId) -> Option<ClosureLock<'_>> {
        let mut busy = self.busy.lock();
        if busy.contains_key(&artifact) {
            return None;
        }
        busy.insert(artifact, false);
        Some(ClosureLock {
            settling: self,
            artifact,
        })
    }

    /// Notes the closure `remote` describes, fetched with `disks` served: a settle lays them
    /// out once the node holds their layers.
    pub(crate) fn note(&self, remote: &RemoteCheckpoint, disks: &[RemoteDisk]) {
        self.noted.lock().note(KnownClosure {
            remote: remote.clone(),
            disks: disks.to_vec(),
        });
        self.laid.lock().remove(&remote.artifact_id);
    }

    /// Notes the closure `remote` describes, held here and restored again with `disks`, where
    /// nothing here knows it yet: a node that restarted knows the closures it holds again as
    /// restores take them.
    pub(crate) fn recall(&self, remote: &RemoteCheckpoint, disks: &[RemoteDisk]) {
        let artifact = remote.artifact_id;
        if disks.is_empty() || self.laid(artifact) {
            return;
        }
        let mut noted = self.noted.lock();
        if !noted.contains(artifact) {
            noted.note(KnownClosure {
                remote: remote.clone(),
                disks: disks.to_vec(),
            });
        }
    }

    /// Forgets the closures that are no longer in `snapshots`, where the last look is
    /// [`FORGET_EVERY`] old at `now`. A directory that does not list forgets nothing.
    fn forget_gone(&self, snapshots: &[PathBuf], now: Instant) {
        let mut forgot = self.forgot.lock();
        if forgot.is_some_and(|last| now.saturating_duration_since(last) < FORGET_EVERY) {
            return;
        }
        *forgot = Some(now);
        drop(forgot);
        // One noted while the directory is read stays, listed or not.
        let until = self.noted.lock().next;
        let mut held: AHashSet<ArtifactId> = AHashSet::new();
        let mut is_listed = false;
        for snapshots in snapshots {
            match std::fs::read_dir(snapshots) {
                Ok(entries) => {
                    is_listed = true;
                    let closures = entries.flatten();
                    held.extend(closures.filter_map(|entry| fetched_artifact(&entry.path())));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                // What a directory that does not read holds is not gone.
                Err(_) => return,
            }
        }
        if !is_listed {
            return;
        }
        self.noted.lock().keep(&held, until);
        // One that is here and laid out is found so again by the next pass that looks at it.
        self.laid.lock().retain(|artifact| held.contains(artifact));
        self.retry.lock().retain(|_, until| *until > now);
    }

    /// Whether the closure of `artifact` held here serves no disk any more.
    pub(crate) fn laid(&self, artifact: ArtifactId) -> bool {
        self.laid.lock().contains(&artifact)
    }

    /// Lets every closure whose settle failed be tried at the next pass.
    pub(crate) fn retry_now(&self) {
        self.retry.lock().clear();
    }

    fn due(&self, artifact: ArtifactId, now: Instant) -> bool {
        self.retry
            .lock()
            .get(&artifact)
            .is_none_or(|until| *until <= now)
    }
}

/// What one settle pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskSettleReport {
    /// Closures with served disks looked at.
    pub candidates: usize,
    /// Of those, the ones whose layers the node does not hold whole yet.
    pub waiting: usize,
    /// Closures fetched for a settle.
    pub fetched: usize,
    /// Disks laid out.
    pub laid: usize,
    /// Settles that failed, or that the ledger had no room for.
    pub failed: usize,
}

/// One closure a pass looks at.
#[derive(Debug)]
struct Candidate {
    artifact: ArtifactId,
    /// What the settle knows of it.
    known: Arc<KnownClosure>,
    /// A pushed checkpoint's closure is fetched where the node does not hold it.
    pushed: bool,
}

/// A served disk a settle lays out: its drive, its document and each layer's file.
#[derive(Debug)]
struct HeldDisk {
    drive: u32,
    document: DiskChainDocument,
    layers: Vec<PathBuf>,
    /// The image of the template that the node holds, and how many layers it is.
    base: Option<(PathBuf, usize)>,
    /// The template's layers, where the node does not hold their image and the root names them.
    named: Option<ChainBase>,
}

impl<D: Driver + 'static> Engine<D> {
    /// One settle pass: each candidate closure whose served disks' layers the node holds whole
    /// has them laid out, one at a time, until `stopped` answers true.
    pub fn settle_disks(&self, stopped: &dyn Fn() -> bool) -> DiskSettleReport {
        let core = &self.core;
        let mut report = DiskSettleReport::default();
        crate::entry::round_disk::sweep(core);
        if !core.assembly.serves_remote() || core.gate.in_inventory() {
            return report;
        }
        let now = Instant::now();
        (core.disk_settling).forget_gone(&core.snapshots_dirs(), now);
        let mut laid_any = false;
        for candidate in self.settle_candidates() {
            if stopped() {
                break;
            }
            if !core.disk_settling.due(candidate.artifact, now) {
                continue;
            }
            report.candidates += 1;
            match self.settle_one(&candidate) {
                Ok(Settled::Waiting) => report.waiting += 1,
                Ok(Settled::Busy) => {}
                Ok(Settled::Laid { fetched, disks }) => {
                    report.fetched += usize::from(fetched);
                    report.laid += disks;
                    laid_any = true;
                }
                Ok(Settled::NoRoom) => report.failed += 1,
                Err(error) => {
                    report.failed += 1;
                    tracing::warn!(artifact = %candidate.artifact, %error, "a served disk was not laid out: it is tried again later");
                    core.disk_settling
                        .retry
                        .lock()
                        .insert(candidate.artifact, Instant::now() + SETTLE_RETRY);
                }
            }
        }
        if laid_any {
            self.disks_settled();
        }
        report
    }

    /// The closures a pass looks at, in order: the pushed checkpoints with disk chains, those
    /// whose distribution asks a flat disk first, then the noted closures.
    fn settle_candidates(&self) -> Vec<Candidate> {
        let core = &self.core;
        let held = self.held_startups();
        // A pushed checkpoint's closure laid out here that went (deleted, or evicted) is laid
        // out no more: its readiness asks again. Only the pushed ones are looked at, a few.
        for startup in &held {
            if startup.closure().is_some()
                && core.disk_settling.laid(startup.artifact)
                && !self.holds_checkpoint(&startup.artifact)
            {
                core.disk_settling.laid.lock().remove(&startup.artifact);
            }
        }
        let mut pushed: Vec<_> = held
            .iter()
            .filter_map(|startup| {
                startup
                    .closure()
                    .map(|closure| (asks_flat_disk(startup), closure))
            })
            .collect();
        // A stable sort: the asked ones first, each in push order.
        pushed.sort_by_key(|(asked, _)| !asked);
        let mut candidates: Vec<Candidate> = pushed
            .into_iter()
            .filter(|(_, closure)| !core.disk_settling.laid(closure.remote.artifact_id))
            .map(|(_, closure)| Candidate {
                artifact: closure.remote.artifact_id,
                known: closure,
                pushed: true,
            })
            .collect();
        let pushed: AHashSet<ArtifactId> = candidates.iter().map(|one| one.artifact).collect();
        let noted = core.disk_settling.noted.lock();
        let laid = core.disk_settling.laid.lock();
        for known in noted.order.values() {
            let artifact = known.remote.artifact_id;
            if !pushed.contains(&artifact) && !laid.contains(&artifact) {
                candidates.push(Candidate {
                    artifact,
                    known: Arc::clone(known),
                    pushed: false,
                });
            }
        }
        candidates
    }

    /// Settles one closure.
    fn settle_one(&self, candidate: &Candidate) -> Result<Settled> {
        let core = &self.core;
        let artifact = candidate.artifact;
        let dirs = core.chain_object_dirs();
        let Some(closure) = core.disk_settling.try_lock(artifact) else {
            return Ok(Settled::Busy);
        };
        let held = self.holds_checkpoint(&artifact);
        let mut fetched = false;
        let directory = if held {
            PathBuf::from(load_checkpoint(core, &artifact)?.directory)
        } else {
            if !candidate.pushed {
                // A noted closure that went: nothing is left to settle.
                core.disk_settling.noted.lock().forget(artifact);
                return Ok(Settled::Waiting);
            }
            let pushed = &candidate.known;
            // Every disk's layers first, so a closure is fetched only to be laid out.
            let comes = pushed.directory(core);
            let mut whole = true;
            for disk in &candidate.known.disks {
                let document = DiskChainDocument::decode(&disk.document)
                    .map_err(|error| {
                        EngineError::invalid(format!(
                            "a disk chain of {artifact} does not decode: {error}"
                        ))
                    })?
                    .into_parts()
                    .0;
                whole &= self.held_disk(&comes, &dirs, disk, &document).is_some();
            }
            if !whole {
                return Ok(Settled::Waiting);
            }
            let asked = crate::entry::remote::FetchFor {
                operation: OperationId::new_create(),
                budget: SETTLE_FETCH_BUDGET,
                reader: crate::node_tenant()?,
                cancel: &crate::subsystems::CancelFlag::new(),
            };
            let sealing = self.fetch_closure_as(
                asked,
                &pushed.remote,
                &pushed.disks,
                crate::entry::RootSet {
                    served: true,
                    assembled: false,
                },
            )?;
            drop(sealing);
            fetched = true;
            PathBuf::from(load_checkpoint(core, &artifact)?.directory)
        };
        closure.is_held();
        if !crate::entry::remote::is_fetched_closure(&directory) {
            // A closure the node built keeps its disks as its capture laid them out: a served
            // one keeps its hold above the device. A settle leaves it alone.
            core.disk_settling.laid.lock().insert(artifact);
            return Ok(Settled::Waiting);
        }
        let served = ServedClosure::read(&directory).map_err(|error| {
            Core::<D>::subsystem("start assembly", "read a served record", error)
        })?;
        let Some(mut served) = served.filter(|served| !served.disks.is_empty()) else {
            core.disk_settling.laid.lock().insert(artifact);
            return Ok(Settled::Laid { fetched, disks: 0 });
        };
        // The disks the closure serves, each with its told base where it was told.
        let mut wanted = Vec::with_capacity(served.disks.len());
        for disk in &served.disks {
            let document = DiskChainDocument::decode(disk.chain.manifest.as_bytes())
                .map_err(|error| {
                    EngineError::invalid(format!(
                        "a served disk chain of {artifact} does not decode: {error}"
                    ))
                })?
                .into_parts()
                .0;
            let told = candidate
                .known
                .disks
                .iter()
                .find(|told| told.drive == disk.drive)
                .cloned()
                .unwrap_or(RemoteDisk {
                    drive: disk.drive,
                    document: Vec::new(),
                    base: None,
                });
            match self.held_disk(&directory, &dirs, &told, &document) {
                Some(held) => wanted.push(held),
                None => return Ok(Settled::Waiting),
            }
        }
        let need = Need {
            staging: 0,
            output: wanted.iter().map(output_bytes).fold(0, u64::saturating_add),
            pins: wanted
                .iter()
                .flat_map(|disk| {
                    let below = disk.base.as_ref().map_or(0, |(_, count)| *count);
                    (disk.document.lowers.iter())
                        .skip(below)
                        .map(|layer| (layer.name.to_string(), layer.encoded_size))
                })
                .collect(),
        };
        let charge = match core.ledger.background(&directory, &need) {
            Ok(charge) => charge,
            Err(refused) => {
                tracing::debug!(%artifact, %refused, "a served disk's lay-out waits for room");
                return Ok(Settled::NoRoom);
            }
        };
        let began = Instant::now();
        let drives: Vec<u32> = wanted.iter().map(|disk| disk.drive).collect();
        for disk in wanted {
            let base = match (disk.base, &disk.named) {
                (Some(held), _) => Some(held),
                (None, Some(named)) => {
                    let until = began + SETTLE_FETCH_BUDGET;
                    let count = usize::try_from(named.layers).unwrap_or(usize::MAX);
                    let below = || Ok(disk.layers.iter().take(count).cloned().collect());
                    let data_dir = core.data_dir_of(&directory);
                    Some(decoded::hold_base(
                        data_dir,
                        &disk.document,
                        named,
                        until,
                        below,
                    )?)
                }
                (None, None) => None,
            };
            core.assembly
                .lay_out_published(
                    &directory,
                    &PublishedDisk {
                        drive: disk.drive,
                        document: disk.document,
                        layers: disk.layers,
                        base,
                    },
                    None,
                )
                .map_err(|error| {
                    Core::<D>::subsystem("start assembly", "lay out a served disk", error)
                })?;
        }
        // The settled record keeps what serves the disks again before the served record drops
        // them: a stop between the two leaves them both served and laid out, which the next
        // settle or eviction finishes.
        let mut settled = read_settled(&directory)?.unwrap_or_else(|| ServedClosure {
            source: served.source.clone(),
            artifact: served.artifact,
            grants: served.grants.clone(),
            memory: None,
            disks: Vec::new(),
            images: Vec::new(),
            image_reads: None,
        });
        for disk in served
            .disks
            .iter()
            .filter(|disk| drives.contains(&disk.drive))
        {
            settled.disks.retain(|known| known.drive != disk.drive);
            settled.disks.push(disk.clone());
        }
        write_record(&directory, SETTLED_DISKS, &settled)?;
        served.disks.retain(|disk| !drives.contains(&disk.drive));
        rewrite_served(&directory, &served)?;
        drop(charge);
        core.disk_settling.laid.lock().insert(artifact);
        core.disk_settling.retry.lock().remove(&artifact);
        tracing::info!(
            %artifact,
            ?drives,
            fetched,
            took_ms = began.elapsed().as_millis() as u64,
            "a served disk is laid out"
        );
        Ok(Settled::Laid {
            fetched,
            disks: drives.len(),
        })
    }

    /// The disk `told` names, its chain `document`, where every layer above its base image is whole
    /// in `dirs`: each layer's file, and the image of its template where the decoded store beside
    /// the closure's `directory` holds it, or else the layers that the disk's root names as the
    /// template's.
    fn held_disk(
        &self,
        directory: &Path,
        dirs: &[PathBuf],
        told: &RemoteDisk,
        document: &DiskChainDocument,
    ) -> Option<HeldDisk> {
        let data_dir = self.core.data_dir_of(directory);
        let base = chain_documents::template_base(&[data_dir], document);
        let named = told
            .base
            .filter(|named| base.is_none() && named.is_under(document));
        let below = base.as_ref().map_or(0, |(_, count)| *count);
        let layers = (document.lowers.iter().enumerate())
            .map(|(index, layer)| {
                let name = layer.name.to_string();
                if index < below {
                    return dirs.first().map(|dir| dir.join(name));
                }
                whole_in(dirs, &name, layer.encoded_size)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(HeldDisk {
            drive: told.drive,
            document: document.clone(),
            layers,
            base,
            named,
        })
    }
}

/// What the guard took back of laid-out closures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LaidEvicted {
    /// Closures whose disks are served again.
    pub(crate) closures: usize,
    /// The bytes that freed now.
    pub(crate) bytes: u64,
}

impl<D: Driver + 'static> Engine<D> {
    /// The disk guard's step over laid-out closures, after every object of the hydration store:
    /// where the filesystem of a data directory's holds is above `capacity.disk.evict_above`, the
    /// disks settles laid out of the closures fetched there are taken back toward
    /// `capacity.disk.evict_to`: the closures no pushed checkpoint names first, then the pushed
    /// checkpoints', those whose distribution asks a flat disk last, each rank the earliest laid
    /// out first. Each closure's disks are served again; a settle lays them out once there is
    /// room. The closures are found by their settled records, which a restart keeps.
    pub(crate) fn guard_laid_disks(&self) -> LaidEvicted {
        let mut evicted = LaidEvicted::default();
        for (data_dir, root) in self.core.shards.dirs() {
            self.guard_laid_disks_of(data_dir, &root.holds(), &mut evicted);
        }
        // A checkpoint whose disk is served again is not settled for its flat disk, and its disk
        // chains make their jobs again.
        if evicted.closures > 0 {
            self.disks_settled();
        }
        evicted
    }

    /// [`Engine::guard_laid_disks`] of the closures in `data_dir`, whose holds are in `holds`.
    fn guard_laid_disks_of(&self, data_dir: &Path, holds: &Path, evicted: &mut LaidEvicted) {
        let core = &self.core;
        let Some(need) = core
            .disk
            .measure(holds)
            .and_then(|reading| crate::flat::eviction_need(reading, core.settings.disk_watermarks))
        else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(data_dir.join("snapshots")) else {
            return;
        };
        let mut freed_here = 0u64;
        let held = self.held_startups();
        let mut order: Vec<(u8, std::time::SystemTime, ArtifactId, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let directory = entry.path();
            let Some(artifact) = fetched_artifact(&directory) else {
                continue;
            };
            let Ok(settled) = std::fs::metadata(directory.join(SETTLED_DISKS)) else {
                continue;
            };
            let rank = held
                .iter()
                .find(|startup| startup.artifact == artifact)
                .map_or(0, |startup| 1 + u8::from(asks_flat_disk(startup)));
            let laid = settled.modified().unwrap_or(std::time::UNIX_EPOCH);
            order.push((rank, laid, artifact, directory));
        }
        order.sort_by_key(|(rank, laid, _, _)| (*rank, *laid));
        for (_, _, artifact, directory) in order {
            if freed_here >= need {
                break;
            }
            match self.unlay_closure(artifact, &directory) {
                Ok(Some(freed)) => {
                    evicted.closures += 1;
                    evicted.bytes = evicted.bytes.saturating_add(freed);
                    freed_here = freed_here.saturating_add(freed);
                    tracing::info!(%artifact, freed, "a laid-out disk is taken back under disk pressure: it is served again");
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%artifact, %error, "a laid-out disk was not taken back");
                }
            }
        }
    }

    /// Serves the disks a settle laid out of the fetched closure of `artifact` in `directory`
    /// again and takes back their lay-out: the served record names them first, then the hold
    /// lets each delta go, then each disk's name is a hole of its size, as a fetch leaves it,
    /// and the settled record goes last. None where the closure's lock is taken or no settle
    /// laid a disk out of it; the bytes freed otherwise.
    fn unlay_closure(&self, artifact: ArtifactId, directory: &Path) -> Result<Option<u64>> {
        use std::os::unix::fs::MetadataExt as _;
        let core = &self.core;
        let Some(_closure) = core.disk_settling.try_lock(artifact) else {
            return Ok(None);
        };
        let Some(settled) = read_settled(directory)? else {
            return Ok(None);
        };
        let read = ServedClosure::read(directory).map_err(|error| {
            Core::<D>::subsystem("start assembly", "read a served record", error)
        })?;
        let mut served = read.unwrap_or_else(|| ServedClosure {
            source: settled.source.clone(),
            artifact: settled.artifact,
            grants: settled.grants.clone(),
            memory: None,
            disks: Vec::new(),
            images: Vec::new(),
            image_reads: None,
        });
        let mut sizes = Vec::with_capacity(settled.disks.len());
        for disk in &settled.disks {
            let document = DiskChainDocument::decode(disk.chain.manifest.as_bytes())
                .map_err(|error| {
                    EngineError::invalid(format!(
                        "a settled disk chain of {artifact} does not decode: {error}"
                    ))
                })?
                .into_parts()
                .0;
            if !served.disks.iter().any(|known| known.drive == disk.drive) {
                served.disks.push(disk.clone());
            }
            sizes.push((disk.drive, document.virtual_size));
        }
        rewrite_served(directory, &served)?;
        // The record first, then the delta, and the hole last. A start that read the record before
        // it was rewritten and finds no delta reads it again, and is refused rather than take the
        // hole for a flat disk; one that finds the hole finds no delta to lay over it either. A
        // run keeps its own links to both.
        let mut freed = 0u64;
        for (drive, size) in sizes {
            freed = freed.saturating_add(core.assembly.unlay_published(directory, drive).map_err(
                |error| Core::<D>::subsystem("start assembly", "take back a laid-out disk", error),
            )?);
            let named = directory.join(agentrun_chains::names::image_name(drive));
            let staged = directory.join(format!(
                ".{}.tmp",
                agentrun_chains::names::image_name(drive)
            ));
            let image = std::fs::symlink_metadata(&named).ok();
            std::fs::File::create(&staged)
                .and_then(|file| file.set_len(size))
                .and_then(|()| std::fs::rename(&staged, &named))
                .map_err(|error| EngineError::Io {
                    what: "stand a hole for a served disk",
                    path: named.clone(),
                    error,
                    location: snafu::location!(),
                })?;
            if let Some(image) = image.filter(|meta| meta.is_file() && meta.nlink() == 1) {
                freed = freed.saturating_add(image.blocks().saturating_mul(512));
            }
        }
        std::fs::remove_file(directory.join(SETTLED_DISKS))
            .or_else(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(error)
                }
            })
            .map_err(|error| EngineError::Io {
                what: "remove a closure's settled record",
                path: directory.join(SETTLED_DISKS),
                error,
                location: snafu::location!(),
            })?;
        core.disk_settling.laid.lock().remove(&artifact);
        Ok(Some(freed))
    }
}

/// How a settle of one closure ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settled {
    /// A layer is not whole yet, or the closure went.
    Waiting,
    /// Another fetch or lay-out of the closure runs.
    Busy,
    /// The maintenance ledger has no room now.
    NoRoom,
    /// Its served disks were laid out.
    Laid { fetched: bool, disks: usize },
}

/// The file of the object `name` whole at `size` in one of `dirs`.
pub(crate) fn whole_in(dirs: &[PathBuf], name: &str, size: u64) -> Option<PathBuf> {
    dirs.iter().map(|dir| dir.join(name)).find(|path| {
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size)
    })
}

/// The bytes a disk's lay-out leaves: the decoded layers above its base.
fn output_bytes(disk: &HeldDisk) -> u64 {
    let below = disk.base.as_ref().map_or(0, |(_, count)| *count);
    disk.document
        .lowers
        .iter()
        .skip(below)
        .map(|layer| layer.layer_size)
        .fold(0, u64::saturating_add)
}

/// Writes `served` as the closure's served record in `directory`, staged and renamed; a record
/// that serves nothing any more is removed. One that names its template's images still serves
/// those a start does not find decoded.
fn rewrite_served(directory: &Path, served: &ServedClosure) -> Result<()> {
    write_record(directory, crate::subsystems::SERVED_CLOSURE, served)
}

/// The closure's record of the disks a settle laid out of it, in `directory`, where it has one.
fn read_settled(directory: &Path) -> Result<Option<ServedClosure>> {
    let path = directory.join(SETTLED_DISKS);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(EngineError::Io {
                what: "read a closure's settled record",
                path,
                error,
                location: snafu::location!(),
            });
        }
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| EngineError::Record {
            what: "a closure's settled record",
            error,
            location: snafu::location!(),
        })
}

/// Writes `record` as the file `name` of the closure in `directory`, staged and renamed; a
/// record that names nothing any more is removed.
fn write_record(directory: &Path, name: &str, record: &ServedClosure) -> Result<()> {
    let path = directory.join(name);
    if record.memory.is_none() && record.disks.is_empty() && record.images.is_empty() {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(EngineError::Io {
                what: "remove a closure's record",
                path,
                error,
                location: snafu::location!(),
            }),
        };
    }
    let bytes = serde_json::to_vec(record).map_err(|error| EngineError::Record {
        what: "a closure's record",
        error,
        location: snafu::location!(),
    })?;
    let staged = directory.join(format!(".{name}.tmp"));
    std::fs::write(&staged, bytes)
        .and_then(|()| std::fs::rename(&staged, &path))
        .map_err(|error| EngineError::Io {
            what: "write a closure's record",
            path,
            error,
            location: snafu::location!(),
        })
}

/// The artifact whose fetched closure `directory` is.
fn fetched_artifact(directory: &Path) -> Option<ArtifactId> {
    let name = directory.file_name()?.to_str()?;
    ArtifactId::parse(name.strip_prefix(crate::entry::remote::FETCHED_CLOSURE)?).ok()
}

/// Whether `startup`'s distribution asks its disk flat.
fn asks_flat_disk(startup: &crate::entry::hydration::HeldStartup) -> bool {
    startup.flat.disk
        && matches!(
            startup.level,
            DistributionLevel::Disk | DistributionLevel::Full
        )
}

#[cfg(test)]
#[path = "disk_settle.test.rs"]
mod tests;
