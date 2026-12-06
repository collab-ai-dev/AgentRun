//! The hydration of the startup checkpoints the cell pushed and the node laid out.
//!
//! A held checkpoint's memory jobs follow its template's level: at every level the chain's head
//! job (`memory-head-<chain>`: each generation's owned bitmap, zero bitmap and frame index,
//! newest generation first); at `full` also the whole chain from generation 0 (`memory-<chain>`,
//! keyed as a running chain's job is): the head objects, then the data objects newest first.
//! A chain decoded here as a flat image makes no job, nor does a checkpoint the node built.
//!
//! A pass derives the jobs again, cancels the fills of jobs no longer derived, and starts each
//! job that misses objects from the node's stores while fewer than eight fill: none while the
//! hydration store's disk is pressed, none while another job of its chain fills (they share the
//! chain's bitmaps), and none within 30 s of the job's last unfinished fill. A job names only the
//! objects the stores lack. Each fill runs on a thread of its own, blocked on
//! the remote process, and its end wakes the next pass.

use std::time::{Duration, Instant};

use agentrun_artifact_format::{ChainObject, GenerationData, MemoryChainDocument, ObjectName};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest, TenantId};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::Grant;
use agentrun_node_channel::records::jobs::{Fate, HydrationJob, JobKind, JobObject};
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

use crate::engine::{Core, Engine};
use crate::entry::maintenance::{publication, publication_store};
use crate::error::{EngineError, Result};
use crate::flat::GenerationNames;
use crate::subsystems::ServedClosure;

/// The period of the hydration loop when nothing wakes it.
pub const HYDRATION_TICK: Duration = Duration::from_secs(5);

/// The most fills that run at once.
pub const MAX_FILLS: usize = 8;

/// How long a job whose fill did not finish waits before it runs again.
pub const FILL_RETRY: Duration = Duration::from_secs(30);

/// A template's distribution level, which a held checkpoint's jobs follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistributionLevel {
    /// The manifests and documents.
    Head,
    /// Also the data a start reads first.
    Hot,
    /// The disk whole.
    Disk,
    /// The disk and the memory whole.
    Full,
}

/// A startup checkpoint the cell pushed, laid out here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldStartup {
    /// The checkpoint.
    pub artifact: ArtifactId,
    /// Its template's level.
    pub level: DistributionLevel,
    /// Its memory chain, where the node fills it: none where the node built the checkpoint or
    /// its publication stores no memory chain.
    memory: Option<HeldChain>,
}

/// A memory chain a held checkpoint's jobs fill.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldChain {
    chain: ChainIdentity,
    generations: Vec<GenerationNames>,
    /// Each generation's bitmaps and frame index, the newest generation first.
    head: Vec<JobObject>,
    /// Each generation's data, the newest generation first.
    data: Vec<JobObject>,
}

impl HeldStartup {
    /// A checkpoint this node built: its objects are the node's own, and nothing is filled.
    pub fn built_here(artifact: ArtifactId, level: DistributionLevel) -> Self {
        HeldStartup {
            artifact,
            level,
            memory: None,
        }
    }

    /// The memory chain its jobs fill, where any.
    pub fn memory_chain(&self) -> Option<ChainIdentity> {
        self.memory.as_ref().map(|held| held.chain)
    }
}

/// What one hydration pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HydrationReport {
    /// Jobs derived.
    pub derived: usize,
    /// Of those, the ones the stores hold whole.
    pub complete: usize,
    /// Fills started.
    pub started: usize,
    /// Fills still running.
    pub running: usize,
    /// Jobs not started: a retry not due, the disk pressed, or every fill taken.
    pub waiting: usize,
    /// Fills cancelled because their job is no longer derived.
    pub cancelled: usize,
    /// The bytes the derived jobs miss.
    pub missing_bytes: u64,
}

/// The held checkpoints and the fills that run.
#[derive(Debug, Default)]
pub(crate) struct Hydration {
    state: Mutex<HydrationState>,
    wake: Condvar,
}

#[derive(Debug, Default)]
struct HydrationState {
    held: Vec<HeldStartup>,
    /// The key of each running fill, with the chain it fills.
    running: Vec<(String, ChainIdentity)>,
    retry: ahash::AHashMap<String, Instant>,
    woken: bool,
}

impl Hydration {
    fn wake(&self) {
        self.state.lock().woken = true;
        self.wake.notify_all();
    }

    /// Waits until something wakes the pass or `period` passes; answers whether something woke
    /// it.
    pub(crate) fn wait(&self, period: Duration) -> bool {
        let mut state = self.state.lock();
        if !state.woken {
            let _ = self.wake.wait_for(&mut state, period);
        }
        std::mem::take(&mut state.woken)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Lays out the pushed startup checkpoint `artifact`, which the remote process serves from
    /// `served`, for `level`: the memory chain's document is written into the publication store,
    /// where the flat memory build reads it, and each object its jobs fill is named with the copy
    /// the root grants it. A memory object that is not named by its content, or that the root
    /// grants no copy of, refuses.
    pub fn lay_out_startup(
        &self,
        artifact: ArtifactId,
        level: DistributionLevel,
        served: Option<&ServedClosure>,
    ) -> Result<HeldStartup> {
        let core = &self.core;
        core.check_alive()?;
        let memory = match served
            .and_then(|served| served.memory.as_ref().map(|chain| (served, chain)))
        {
            None => None,
            Some((served, chain)) => {
                let frozen =
                    MemoryChainDocument::decode(chain.manifest.as_bytes()).map_err(|error| {
                        EngineError::invalid(format!(
                            "the memory chain of {artifact} does not decode: {error}"
                        ))
                    })?;
                let identity = frozen.identity();
                if *identity.as_bytes() != *chain.document.as_bytes() {
                    return Err(EngineError::invalid(format!(
                        "the memory chain of {artifact} names {} and holds another document",
                        chain.document
                    )));
                }
                let chain_held =
                    held_chain(identity, frozen.document(), &served.source, &served.grants)?;
                publication_store(&core.settings)?
                    .write_object(
                        &ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes())),
                        frozen.bytes(),
                    )
                    .map_err(publication("write a pushed memory chain's document"))?;
                Some(chain_held)
            }
        };
        Ok(HeldStartup {
            artifact,
            level,
            memory,
        })
    }

    /// The startup checkpoints laid out here, replacing the set before; wakes the hydration
    /// pass.
    pub fn hold_startups(&self, held: Vec<HeldStartup>) {
        let hydration = &self.core.hydration;
        hydration.state.lock().held = held;
        hydration.wake();
    }

    /// One hydration pass.
    pub fn hydrate(&self) -> HydrationReport {
        let core = &self.core;
        let mut report = HydrationReport::default();
        if core.check_alive().is_err() || !core.remote.fills() {
            return report;
        }
        let tenant = match crate::entry::startup::node_tenant() {
            Ok(tenant) => tenant,
            Err(error) => {
                tracing::warn!(%error, "no hydration runs");
                return report;
            }
        };
        let held = core.hydration.state.lock().held.clone();
        let jobs = derive(core, &held, tenant);
        report.derived = jobs.len();
        let running = core.hydration.state.lock().running.clone();
        for (key, _) in running
            .iter()
            .filter(|(key, _)| !jobs.iter().any(|(_, job)| &job.key == key))
        {
            report.cancelled += 1;
            if let Err(error) = core.remote.cancel_fill(key) {
                tracing::warn!(%error, key, "a fill's cancel failed");
            }
        }
        let dirs = core.chain_object_dirs();
        let pressed = core.settings.hydration_dirs.first().is_some_and(|dir| {
            crate::entry::flat_build::pressed(core.disk.measure(dir), core.settings.disk_watermarks)
        });
        let now = Instant::now();
        for (chain, mut job) in jobs {
            job.objects.retain(|object| !held_whole(&dirs, object));
            if job.objects.is_empty() {
                report.complete += 1;
                continue;
            }
            report.missing_bytes += job.objects.iter().map(|object| object.size).sum::<u64>();
            {
                let mut state = core.hydration.state.lock();
                if state.running.iter().any(|(key, _)| *key == job.key) {
                    report.running += 1;
                    continue;
                }
                // A chain's jobs share its bitmaps: one fills at a time, so neither finds the
                // other's objects busy.
                if pressed
                    || state.running.len() >= MAX_FILLS
                    || state.running.iter().any(|(_, running)| *running == chain)
                    || state.retry.get(&job.key).is_some_and(|due| *due > now)
                {
                    report.waiting += 1;
                    continue;
                }
                state.running.push((job.key.clone(), chain));
            }
            report.started += 1;
            self.spawn_fill(job);
        }
        report
    }

    /// Runs the fill of `job` on a thread of its own.
    fn spawn_fill(&self, job: HydrationJob) {
        let engine = self.clone();
        let key = job.key.clone();
        let spawned = std::thread::Builder::new()
            .name("hydration-fill".to_owned())
            .spawn(move || engine.run_fill(&job));
        if let Err(error) = spawned {
            tracing::warn!(%error, key, "a fill's thread did not start");
            self.fill_ended(&key, false);
        }
    }

    fn run_fill(&self, job: &HydrationJob) {
        let started = Instant::now();
        let finished = match self.core.remote.fill(job) {
            Ok(outcome) => {
                let count = |wanted: fn(&Fate) -> bool| {
                    outcome
                        .objects
                        .iter()
                        .filter(|object| wanted(&object.fate))
                        .count()
                };
                let filled_bytes: u64 = outcome
                    .objects
                    .iter()
                    .filter(|object| matches!(object.fate, Fate::Filled))
                    .filter_map(|object| {
                        job.objects
                            .iter()
                            .find(|asked| asked.digest == object.digest)
                            .map(|asked| asked.size)
                    })
                    .sum();
                let filled = count(|fate| matches!(fate, Fate::Filled));
                let held = count(|fate| matches!(fate, Fate::Held));
                let unfinished = job.objects.len().saturating_sub(filled + held);
                tracing::info!(
                    key = %job.key,
                    objects = job.objects.len(),
                    filled,
                    held,
                    unfinished,
                    filled_bytes,
                    took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "a hydration fill ended"
                );
                unfinished == 0
            }
            Err(error) => {
                tracing::warn!(key = %job.key, %error, "a hydration fill failed");
                false
            }
        };
        self.fill_ended(&job.key, finished);
    }

    fn fill_ended(&self, key: &str, finished: bool) {
        let hydration = &self.core.hydration;
        {
            let mut state = hydration.state.lock();
            state.running.retain(|(running, _)| running != key);
            if finished {
                state.retry.remove(key);
            } else {
                state
                    .retry
                    .insert(key.to_owned(), Instant::now() + FILL_RETRY);
            }
        }
        hydration.wake();
    }

    /// Waits until a held set, a fill's end or `period` wakes the next pass; answers whether
    /// something woke it.
    pub fn wait_hydration(&self, period: Duration) -> bool {
        self.core.hydration.wait(period)
    }
}

/// The jobs of `held`, each once by key with the chain it fills: every memory head job and
/// whole-chain job in the set's order.
fn derive<D: Driver + 'static>(
    core: &Core<D>,
    held: &[HeldStartup],
    tenant: TenantId,
) -> Vec<(ChainIdentity, HydrationJob)> {
    let mut jobs: Vec<(ChainIdentity, HydrationJob)> = Vec::new();
    let mut push = |chain: ChainIdentity, key: String, objects: Vec<JobObject>| {
        if !jobs.iter().any(|(_, job)| job.key == key) {
            jobs.push((
                chain,
                HydrationJob {
                    version: RecordVersion::CURRENT,
                    key,
                    kind: JobKind::Memory,
                    tenant_id: tenant,
                    objects,
                    hot: None,
                },
            ));
        }
    };
    for startup in held {
        let Some(memory) = &startup.memory else {
            continue;
        };
        if decoded_here(core, memory) {
            continue;
        }
        push(
            memory.chain,
            format!("memory-head-{}", memory.chain),
            memory.head.clone(),
        );
        if startup.level == DistributionLevel::Full {
            let mut objects = memory.head.clone();
            for object in &memory.data {
                if !objects.iter().any(|known| known.digest == object.digest) {
                    objects.push(object.clone());
                }
            }
            push(memory.chain, format!("memory-{}", memory.chain), objects);
        }
    }
    jobs
}

/// Whether a flat image of the whole chain is offered here: its objects are redundant.
fn decoded_here<D: Driver + 'static>(core: &Core<D>, memory: &HeldChain) -> bool {
    core.flat
        .offer(&memory.generations)
        .is_some_and(|offer| offer.generations == memory.generations.len())
}

/// Whether one of `dirs` holds `object` whole.
fn held_whole(dirs: &[std::path::PathBuf], object: &JobObject) -> bool {
    let name = ObjectName::Content(object.digest).to_string();
    dirs.iter().any(|dir| {
        std::fs::symlink_metadata(dir.join(&name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
    })
}

/// The jobs' view of the chain `document`, its objects read by `source` under the copies
/// `grants` name.
fn held_chain(
    chain: ChainIdentity,
    document: &MemoryChainDocument,
    source: &str,
    grants: &[Grant],
) -> Result<HeldChain> {
    let mut head: Vec<JobObject> = Vec::new();
    let mut data: Vec<JobObject> = Vec::new();
    let add = |into: &mut Vec<JobObject>, object: &ChainObject| -> Result<()> {
        let object = job_object(object, source, grants)?;
        if !into.iter().any(|known| known.digest == object.digest) {
            into.push(object);
        }
        Ok(())
    };
    for generation in document.generations.iter().rev() {
        add(&mut head, &generation.owned)?;
        add(&mut head, &generation.zero)?;
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object } => add(&mut data, object)?,
            GenerationData::Zfile { object, index, .. } => {
                add(&mut head, index)?;
                add(&mut data, object)?;
            }
        }
    }
    Ok(HeldChain {
        chain,
        generations: GenerationNames::of_chain(document),
        head,
        data,
    })
}

/// One object of a fill: named by its content, read under the copy the root grants it.
fn job_object(object: &ChainObject, source: &str, grants: &[Grant]) -> Result<JobObject> {
    let ObjectName::Content(digest) = object.name else {
        return Err(EngineError::invalid(format!(
            "the chain object {} is not named by its content",
            object.name
        )));
    };
    let blob = object.name.to_string();
    let grant = grants
        .iter()
        .find(|grant| grant.blob == blob)
        .ok_or_else(|| EngineError::invalid(format!("the root grants no copy of {blob}")))?;
    Ok(JobObject {
        source: source.to_owned(),
        blob,
        copy: grant.copy,
        digest,
        size: object.size,
        extents: Vec::new(),
    })
}

#[cfg(test)]
#[path = "hydration.test.rs"]
mod tests;
