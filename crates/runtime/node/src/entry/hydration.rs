//! The hydration of the memory chains running guests read and of the startup checkpoints the
//! cell pushed and the node laid out.
//!
//! Each run that maps a memory device of the remote process makes its chain's whole job
//! (`memory-<chain>`, read for the run's tenant) unless `hydration.automatic` is off: its head
//! objects, then its data objects newest first, from generation 0. Each root device a run stands
//! on makes its disk chain's job (`rootfs-<document>`): the chain's layers in chain order. A held checkpoint's memory
//! jobs follow its template's level: at every level the chain's head job (`memory-head-<chain>`:
//! each generation's owned bitmap, zero bitmap and frame index, newest generation first); at
//! `full` also the whole chain, keyed as a running chain's job is, so the two share one fill.
//! Its disk jobs follow its memory jobs: at every level each disk chain's head job
//! (`rootfs-head-<document>`: the bootstrap extents its document does not carry, warmed into the
//! sparse cache), at `disk` and `full` also the whole chain, keyed as a running disk's job is. At
//! `hot` its hot jobs follow every disk job: its memory chain's playback plan (`hot-memory-<chain>`),
//! each disk chain's read record (`hot-rootfs-<document>`) and each overlay image's recorded first
//! reads (`hot-image-<chain>-<reads>`, the image's chain identity and a digest of the reads), cut at `hydration.hot_memory_cap_bytes`,
//! `hydration.hot_disk_cap_bytes` and `hydration.hot_image_cap_bytes`,
//! warmed into the sparse cache, held in the ledger of hot entries (`hot`). Between the disk and
//! the hot jobs, each image of a template held at its head whose chain the node was told makes
//! its head job (`image-head-<assembly>`), read under the template's manifest digest by the
//! copies its push names: the bootstrap extents its document does not carry, warmed into the
//! sparse cache, or the layers whole for an image of an overlay's metadata. A checkpoint whose
//! image records named a chain the node was not told keeps them, and lays them out again once a
//! template becomes held. A finished head job counts as held for 15 minutes, a hot job for an
//! hour. A memory chain decoded here as a flat image makes no job, nor does an image decoded
//! here, nor a checkpoint the node built.
//!
//! A pass derives the jobs again, running chains first, cancels the fills of jobs no longer
//! derived, and walks the queue: the jobs that waited at the last pass in their places, less
//! those no longer derived or now running; then the jobs of the sandboxes that started running
//! since, in start order; then every other job in derivation order. It starts each job that
//! misses objects from the node's stores while fewer than `hydration.max_fills` of its kind
//! fill (memory chains, and everything else): none while every disk of the hydration store is pressed,
//! none while another job of its chain fills (they share the chain's bitmaps), and none within
//! 30 s of the job's last unfinished fill. The disk of a running guest waits
//! `hydration.disk_delay_secs` from when a pass first saw it run, so that a burst's link goes to
//! its memory first. A job not started keeps its place and the walk goes on. A job names only
//! the objects the stores lack.
//!
//! After the jobs come the templates that restores left to the loop
//! ([`Engine::pull_in_background`]): a restore maps the template's images from served devices,
//! and only later starts want them decoded. Each is pulled whole once
//! `hydration.disk_delay_secs` passed since the first restore that asked, as one fill of a disk
//! with the same number, pressure and retry; after [`PULL_TRIES`] failures it is left to the
//! template's next start. Its fetches wait with the fills of disks until a boot joins it.
//!
//! Each fill runs on a thread of its own, blocked on the remote process, and its end wakes the
//! next pass, as does a sandbox that started running. While starts are hot (a create runs, or
//! the last ended less than 100 ms ago) passes are spaced 250 ms apart from their beginnings,
//! so one pass takes every sandbox that started meanwhile.
//!
//! A held checkpoint is *ready* once each flat form its template's ask names is settled: a flat
//! disk (asked at `disk` and `full`) where it has no disk chain to lay out, a flat memory image
//! (asked at `full`) where it has no memory chain or the chain is decoded here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{
    ChainObject, DiskChainDocument, GenerationData, MemoryChainDocument, ObjectName, RootRole,
};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest, SandboxId, TenantId};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::{Grant, LogicalExtent};
use agentrun_node_channel::records::jobs::{
    Fate, ForgetRanges, HotJob, HotOutcome, HotRange, HydrationJob, JobKind, JobObject,
};
use agentrun_remote_reads::ObjectRef;
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

use crate::engine::{Core, Engine};
use crate::entry::maintenance::{publication, publication_store};
use crate::entry::pull::TemplatePull;
use crate::error::{EngineError, Result};
use crate::flat::GenerationNames;
use crate::hot::{Clock, HOT_HELD, Here, HotLedger, LOOK_EVERY};
use crate::hydrated::Standings;
use crate::metrics::{FilledKind, METRICS};
use crate::subsystems::{FetchPurpose, ServedClosure, ServedDisk};

/// The period of the hydration loop when nothing wakes it.
pub const HYDRATION_TICK: Duration = Duration::from_secs(5);

/// How often the sparse cache comes down to its budget.
const SPARSE_SWEEP: Duration = Duration::from_secs(60);

/// How long a job whose fill did not finish waits before it runs again.
pub const FILL_RETRY: Duration = Duration::from_secs(30);

/// How long a finished head job of extents counts as held.
pub const HEAD_HELD: Duration = Duration::from_secs(15 * 60);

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

/// The settled forms a template's distribution asks of its startup checkpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatAsk {
    /// A flat disk: heeded at `disk` and `full`.
    pub disk: bool,
    /// A flat memory image: heeded at `full`.
    pub memory: bool,
}

/// A startup checkpoint the cell pushed, laid out here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldStartup {
    /// The checkpoint.
    pub artifact: ArtifactId,
    /// Its template's level.
    pub level: DistributionLevel,
    /// The settled forms its template asks.
    pub flat: FlatAsk,
    /// Its memory chain, where the node fills it: none where the node built the checkpoint or
    /// its publication stores no memory chain.
    memory: Option<Box<HeldChain>>,
    /// Its disk chains, where the node fills them.
    disks: Vec<HeldStartupDisk>,
    /// The hot jobs of its chains, memory first; each pass gives them the node's cap.
    hot: Vec<HotChain>,
    /// The references whose starts use its hot data: its own, and its template's where known.
    starts: Vec<String>,
    /// What fetches its closure for a settle of its disks, where it has disk chains.
    closure: Option<Arc<crate::entry::disk_settle::KnownClosure>>,
    /// What lays its image records out again, where one named an image whose chain the node
    /// was not told, or whose layers the push names no copy of, when they were laid out.
    images_pending: Option<Arc<PendingImages>>,
}

/// What lays out the image records of a held checkpoint again: the document with the key of its
/// copy, what its images' layers are read by, and their copies.
#[derive(Debug, PartialEq, Eq)]
struct PendingImages {
    named: (agentrun_artifact_format::SizedObject, String),
    source: String,
    copies: std::collections::BTreeMap<String, String>,
}

/// A chain a held checkpoint's hot job warms.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HotChain {
    key: String,
    /// The chain's document.
    document: ObjectDigest,
    kind: JobKind,
    job: HotJob,
    /// The assembly of the overlay image the job warms, where it warms one: no job is derived
    /// while the node holds the image decoded.
    image: Option<[u8; 32]>,
}

/// What a lay-out of a pushed startup checkpoint's image reads made of its images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaidImages {
    /// Images warmed: a hot job of each.
    pub warmed: usize,
    /// Images the node holds decoded: their hot chain makes no job while the file is there.
    pub decoded: usize,
    /// Images whose chain the node was never told, or a layer of which has no known copy.
    pub unknown: usize,
    /// Images whose record does not fit their chain.
    pub unfit: usize,
}

/// A disk chain a held checkpoint's jobs fill.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldStartupDisk {
    /// The chain's layers, whole.
    whole: HeldDisk,
    /// The bootstrap extents its document does not carry, by object.
    head: Vec<JobObject>,
}

/// A memory chain a job fills.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldChain {
    chain: ChainIdentity,
    generations: Vec<GenerationNames>,
    /// Each generation's bitmaps and frame index, the newest generation first.
    head: Vec<JobObject>,
    /// The first generation whose data is read from its object: a run over a base that this node
    /// holds decoded reads none of the data below.
    from: usize,
    /// The data of each generation from `from` on, the newest generation first.
    data: Vec<JobObject>,
}

impl HeldStartup {
    /// A checkpoint this node built: its objects are the node's own, and nothing is filled.
    pub fn built_here(artifact: ArtifactId, level: DistributionLevel) -> Self {
        HeldStartup {
            starts: vec![artifact.to_string()],
            artifact,
            level,
            flat: FlatAsk::default(),
            memory: None,
            disks: Vec::new(),
            hot: Vec::new(),
            closure: None,
            images_pending: None,
        }
    }

    /// Keeps `remote` and its chained `disks`, from which a settle fetches the checkpoint's
    /// closure to lay its disks out; a checkpoint with no disk chain keeps nothing.
    pub fn with_closure(
        mut self,
        remote: crate::RemoteCheckpoint,
        disks: Vec<crate::RemoteDisk>,
    ) -> Self {
        if !self.disks.is_empty() {
            self.closure = Some(Arc::new(crate::entry::disk_settle::KnownClosure {
                remote,
                disks,
            }));
        }
        self
    }

    /// What fetches its closure for a settle of its disks.
    pub(crate) fn closure(&self) -> Option<Arc<crate::entry::disk_settle::KnownClosure>> {
        self.closure.clone()
    }

    /// The same checkpoint, a startup checkpoint of the template `reference`: a start of that
    /// template uses its hot data.
    pub fn of_template(mut self, reference: &str) -> Self {
        if !self.starts.iter().any(|known| known == reference) {
            self.starts.push(reference.to_owned());
        }
        self
    }

    /// The memory chain its jobs fill, where any.
    pub fn memory_chain(&self) -> Option<ChainIdentity> {
        self.memory.as_ref().map(|held| held.chain)
    }

    /// Whether one of its image records names an image whose chain the node was not told, or
    /// whose layers the push names no copy of, when it was laid out:
    /// [`Engine::relay_startup_images`] lays them out again.
    pub fn images_pending(&self) -> bool {
        self.images_pending.is_some()
    }

    /// Whether each flat form its ask names is settled; `decoded` answers whether its memory
    /// chain is decoded here.
    fn ready(&self, decoded: impl Fn(&HeldChain) -> bool, laid: bool) -> bool {
        let disk = !self.flat.disk
            || !matches!(
                self.level,
                DistributionLevel::Disk | DistributionLevel::Full
            )
            || self.disks.is_empty()
            || laid;
        let memory = !self.flat.memory
            || self.level != DistributionLevel::Full
            || self.memory.as_deref().is_none_or(decoded);
        disk && memory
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
    /// Of the waiting, the jobs of memory chains.
    pub waiting_memory: usize,
    /// Fills cancelled because their job is no longer derived.
    pub cancelled: usize,
    /// Of the waiting, the jobs whose missing bytes the store's budget has no room for.
    pub over_budget: usize,
    /// The bytes the derived jobs miss.
    pub missing_bytes: u64,
}

/// What the counts of the fills and of the waiting jobs call a job of `kind`.
fn filled_kind(kind: JobKind) -> FilledKind {
    if kind == JobKind::Memory {
        FilledKind::Memory
    } else {
        FilledKind::Disk
    }
}

/// The held checkpoints and the fills that run.
#[derive(Debug, Default)]
pub(crate) struct Hydration {
    state: Mutex<HydrationState>,
    wake: Condvar,
    /// The last start of each template, by reference, and of each checkpoint, by artifact.
    started: Mutex<ahash::AHashMap<String, Instant>>,
    /// The creates that run, and when the last one ended.
    creates: Mutex<(usize, Option<Instant>)>,
}

impl Hydration {
    /// The startup checkpoint pushed here whose memory chain is `chain`.
    pub(crate) fn pushed_of(&self, chain: &ChainIdentity) -> Option<ArtifactId> {
        let state = self.state.lock();
        let mut held = state.held.iter();
        held.find(|startup| startup.memory_chain().as_ref() == Some(chain))
            .map(|startup| startup.artifact)
    }

    /// The memory chains of the startup checkpoints pushed here.
    pub(crate) fn pushed_chains(&self) -> Vec<ChainIdentity> {
        self.state
            .lock()
            .held
            .iter()
            .filter_map(HeldStartup::memory_chain)
            .collect()
    }
}

/// How long after the last create ends starts stay hot.
const STARTS_COOL: Duration = Duration::from_millis(100);

/// The least time from one pass's beginning to the next's while starts are hot.
pub const HOT_PASS_SPACING: Duration = Duration::from_millis(250);

/// A create that runs, until dropped.
#[derive(Debug)]
pub(crate) struct CreateRunning<'a> {
    hydration: &'a Hydration,
}

impl Drop for CreateRunning<'_> {
    fn drop(&mut self) {
        let mut creates = self.hydration.creates.lock();
        creates.0 = creates.0.saturating_sub(1);
        creates.1 = Some(Instant::now());
    }
}

/// A fill that runs: its job's key and kind, and the document of the chain it fills. A
/// template's pull fills no one chain and counts among the disks.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunningFill {
    key: String,
    chain: Option<ObjectDigest>,
    kind: JobKind,
}

/// A template that restores left to the loop: they map its images from served devices, and
/// later starts want it whole.
#[derive(Clone, Debug)]
struct WantedTemplate {
    pull: TemplatePull,
    /// How long one pull may take.
    budget: Duration,
    /// When the first restore asked.
    since: Instant,
    /// The pulls that failed.
    failures: u32,
}

impl WantedTemplate {
    /// Its pull's key among the fills.
    fn key(&self) -> String {
        format!("template-{}", self.pull.template.reference)
    }
}

/// A digest of the extents `reads`, to tell one image's records apart.
fn reads_digest(reads: &[agentrun_artifact_format::Extent]) -> u64 {
    let mut bytes = Vec::with_capacity(reads.len() * 16);
    for extent in reads {
        bytes.extend_from_slice(&extent.offset.to_le_bytes());
        bytes.extend_from_slice(&extent.length.to_le_bytes());
    }
    let digest = ObjectDigest::of_bytes(&bytes);
    (digest.as_bytes().iter().take(8)).fold(0, |high, byte| high << 8 | u64::from(*byte))
}

/// The file under the data directory that keeps the ledger of hot entries.
const HOT_FILE: &str = "hot-entries.json";

/// The longest the last starts of the hot entries go unkept while nothing else of them changes.
const HOT_KEPT_EVERY: Duration = Duration::from_secs(10 * 60);

/// The pulls of one template that may fail before the loop leaves it to the template's next
/// start.
pub const PULL_TRIES: u32 = 3;

#[derive(Debug, Default)]
struct HydrationState {
    held: Vec<HeldStartup>,
    running: Vec<RunningFill>,
    /// The templates to pull, in the order they were asked for.
    templates: Vec<WantedTemplate>,
    retry: ahash::AHashMap<String, Instant>,
    /// Each finished head job of extents, until it counts as held no more.
    ranged: ahash::AHashMap<String, Instant>,
    /// The memory chains of the running guests' closures, by document, source and the first
    /// generation they read data of, as the last pass read them.
    chains: ahash::AHashMap<(ObjectDigest, String, usize), Arc<HeldChain>>,
    /// Their disk chains, likewise.
    disks: ahash::AHashMap<(ObjectDigest, String), Arc<HeldDisk>>,
    /// When a pass first saw each of those disk chains' documents run.
    disks_since: ahash::AHashMap<ObjectDigest, Instant>,
    /// What this engine last added to the process's waiting jobs, of memory and of disks, and to
    /// its missing bytes.
    reported: ([i64; 2], i64),
    /// The bytes each running fill of the store misses, by key: what it commits of the budget.
    committed: ahash::AHashMap<String, u64>,
    /// What an eviction may take of the store's objects, as the last pass found.
    standings: Arc<Standings>,
    /// The hot entries.
    hot: HotLedger,
    /// When what the stores hold of them was last looked at.
    hot_looked: Option<Instant>,
    /// When the sparse cache was last brought down to its budget.
    sparse_swept: Option<Instant>,
    /// When their file was last written, or read by the first pass; none before that.
    hot_kept: Option<Instant>,
    /// What entries that are gone brought in and the remote process has not let go of yet.
    unforgotten: Vec<HotRange>,
    /// What this engine last added to the process's hot entries, held bytes, budget and cut bytes.
    hot_reported: (i64, i64, i64, i64),
    /// The held checkpoints whose asked flat forms are settled.
    ready: Vec<ArtifactId>,
    /// The keys of the jobs that waited at the last pass, in their places.
    queue: Vec<String>,
    /// The keys of the jobs the last pass found held whole.
    complete: ahash::AHashSet<String>,
    /// The sandboxes that started running since the last pass, in start order.
    started: Vec<SandboxId>,
    woken: bool,
}

impl Hydration {
    /// Records a start of `reference`: a template's or a checkpoint's.
    pub(crate) fn started(&self, reference: String) {
        self.started.lock().insert(reference, Instant::now());
    }

    /// Forgets the starts that are `idle` ago: to the hot entries they are none.
    fn forget_starts(&self, now: Instant, idle: Duration) {
        let mut started = self.started.lock();
        started.retain(|_, at| now.saturating_duration_since(*at) < idle);
    }

    /// Takes in the starts an earlier process knew of, but where this one knows of a later.
    fn started_before(&self, starts: Vec<(String, Instant)>) {
        let mut started = self.started.lock();
        for (reference, at) in starts {
            let known = started.entry(reference).or_insert(at);
            *known = at.max(*known);
        }
    }

    /// The last start of any of `references`.
    fn last_start(&self, references: &[String]) -> Option<Instant> {
        let started = self.started.lock();
        references
            .iter()
            .filter_map(|reference| started.get(reference).copied())
            .max()
    }

    /// Marks a create running until the answer is dropped.
    pub(crate) fn create_running(&self) -> CreateRunning<'_> {
        self.creates.lock().0 += 1;
        CreateRunning { hydration: self }
    }

    /// Whether a create or a restore runs now.
    pub(crate) fn starts_run(&self) -> bool {
        self.creates.lock().0 > 0
    }

    /// Whether starts are hot at `now`: a create runs, or the last ended less than 100 ms ago.
    fn starts_hot(&self, now: Instant) -> bool {
        let creates = self.creates.lock();
        creates.0 > 0
            || creates
                .1
                .is_some_and(|ended| now.saturating_duration_since(ended) < STARTS_COOL)
    }

    /// Records that `sandbox` started running and wakes the next pass: its jobs go first after
    /// those that waited.
    pub(crate) fn started_running(&self, sandbox: SandboxId) {
        let mut state = self.state.lock();
        if !state.started.contains(&sandbox) {
            state.started.push(sandbox);
        }
        state.woken = true;
        drop(state);
        self.wake.notify_all();
    }

    /// Wants the template of `pull` held whole, pulled within `budget`; one already wanted keeps
    /// its place and its time.
    pub(crate) fn want_template(&self, pull: TemplatePull, budget: Duration) {
        let mut state = self.state.lock();
        let reference = &pull.template.reference;
        if (state.templates.iter()).any(|wanted| &wanted.pull.template.reference == reference) {
            return;
        }
        state.templates.push(WantedTemplate {
            pull,
            budget,
            since: Instant::now(),
            failures: 0,
        });
    }

    /// Whether the template `reference` is wanted whole and not pulled yet.
    pub(crate) fn wants_template(&self, reference: &str) -> bool {
        (self.state.lock().templates.iter())
            .any(|wanted| wanted.pull.template.reference == reference)
    }

    /// Wakes the next pass.
    pub(crate) fn wake(&self) {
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
    /// `served`, for `level`; `disks` are the disk chains a restore of it would serve, beside
    /// those `served` names. The memory chain's document is written into the publication store,
    /// where the flat memory build reads it, and each object its jobs fill, of the memory chain
    /// and of each disk chain, is named with the copy the root grants it. An object that is not
    /// named by its content, or that the root grants no copy of, refuses.
    pub fn lay_out_startup(
        &self,
        artifact: ArtifactId,
        level: DistributionLevel,
        served: Option<&ServedClosure>,
        disks: &[crate::RemoteDisk],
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
                let chain_held = held_chain(
                    identity,
                    frozen.document(),
                    0,
                    &served.source,
                    &served.grants,
                )?;
                publication_store(&core.settings)?
                    .write_object(
                        &ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes())),
                        frozen.bytes(),
                    )
                    .map_err(publication("write a pushed memory chain's document"))?;
                Some(Box::new(chain_held))
            }
        };
        let mut hot = Vec::new();
        if let (Some(served), Some(chain)) = (served, served.and_then(|s| s.memory.as_ref())) {
            hot.push(HotChain {
                key: format!("hot-memory-{}", chain.document),
                document: chain.document,
                kind: JobKind::Memory,
                job: HotJob::Memory {
                    source: served.source.clone(),
                    manifest: chain.manifest.clone(),
                    grants: served.grants.clone(),
                    cap_bytes: 0,
                },
                image: None,
            });
        }
        let disks = match served {
            None => Vec::new(),
            Some(served) => {
                let mut chains = served.disks.clone();
                for disk in disks {
                    if !chains.iter().any(|known| known.drive == disk.drive) {
                        chains.push(crate::entry::remote::served_disk(&artifact, disk)?);
                    }
                }
                for disk in &chains {
                    hot.push(HotChain {
                        key: format!("hot-rootfs-{}", disk.chain.document),
                        document: disk.chain.document,
                        kind: JobKind::Rootfs,
                        job: HotJob::Disk {
                            source: served.source.clone(),
                            manifest: disk.chain.manifest.clone(),
                            grants: served.grants.clone(),
                            hint: Vec::new(),
                            cap_bytes: 0,
                        },
                        image: None,
                    });
                }
                chains
                    .iter()
                    .map(|disk| {
                        let (whole, head) = disk_objects(served, disk)?;
                        Ok(HeldStartupDisk { whole, head })
                    })
                    .collect::<Result<Vec<_>>>()?
            }
        };
        Ok(HeldStartup {
            starts: vec![artifact.to_string()],
            artifact,
            level,
            flat: FlatAsk::default(),
            memory,
            disks,
            hot,
            closure: None,
            images_pending: None,
        })
    }

    /// Lays out the overlay images the image-reads document `named` (with the key of its copy)
    /// records the first reads of, for the held checkpoint `held` read for `source`: the document
    /// is fetched into the publication store, and each image the node was told the chain of makes
    /// a hot chain of its records, its layers read by `copies` (the template's, by object name),
    /// whose job each pass derives while the node does not hold the image decoded. A document
    /// that is not read or does not decode lays out no image; the checkpoint is held all the
    /// same. Where an image's chain was not told, or the push names no copy of its layers, the
    /// checkpoint keeps what lays its records out again ([`Engine::relay_startup_images`]).
    pub fn lay_out_startup_images(
        &self,
        held: &mut HeldStartup,
        named: Option<&(agentrun_artifact_format::SizedObject, String)>,
        source: &str,
        copies: &std::collections::BTreeMap<String, String>,
    ) -> LaidImages {
        let Some((object, key)) = named else {
            return LaidImages::default();
        };
        let laid = self.lay_out_named_images(held, object, key, source, copies);
        held.images_pending = (laid.unknown > 0).then(|| {
            Arc::new(PendingImages {
                named: (*object, key.clone()),
                source: source.to_owned(),
                copies: copies.clone(),
            })
        });
        laid
    }

    /// Lays out again the image records of `held`, where its lay-out found an image whose chain
    /// the node was not told: a pull or a head hold of its template that told the node the chain
    /// since makes the image's hot chain. Answers whether the checkpoint changed.
    pub fn relay_startup_images(&self, held: &mut HeldStartup) -> bool {
        let Some(pending) = held.images_pending.clone() else {
            return false;
        };
        let before = (held.hot.len(), held.images_pending.is_some());
        self.lay_out_startup_images(held, Some(&pending.named), &pending.source, &pending.copies);
        (held.hot.len(), held.images_pending.is_some()) != before
    }

    /// [`Engine::lay_out_startup_images`] of the document `object`, its copy's key `key`.
    fn lay_out_named_images(
        &self,
        held: &mut HeldStartup,
        object: &agentrun_artifact_format::SizedObject,
        key: &str,
        source: &str,
        copies: &std::collections::BTreeMap<String, String>,
    ) -> LaidImages {
        let mut laid = LaidImages::default();
        let document = match self.image_reads_document(object, key) {
            Ok(document) => document,
            Err(reason) => {
                tracing::warn!(artifact = %held.artifact, document = %object.name, %reason, "a pushed startup checkpoint's image reads are not read: it warms no image");
                return laid;
            }
        };
        let data_dir = &self.core.settings.data_dir;
        for record in &document.images {
            let Some(chain) =
                crate::subsystems::chain_documents::told_identity(data_dir, &record.image)
            else {
                laid.unknown += 1;
                continue;
            };
            let assembly = *chain.document().assembly_digest().as_bytes();
            // An image held decoded keeps its entry: each pass derives its job only while the
            // node does not hold the decoded file, so a file that goes is warmed again.
            let decoded = image_held(&self.core, &assembly);
            let Some(reads) = document.reads_of(record.image, chain.document()) else {
                laid.unfit += 1;
                continue;
            };
            let grants: Option<Vec<Grant>> = chain
                .document()
                .lowers
                .iter()
                .map(|layer| {
                    let name = layer.name.to_string();
                    let copy = copies.get(&name)?;
                    Some(Grant {
                        copy: agentrun_identity::CopyId::parse(copy).ok()?,
                        blob: name,
                    })
                })
                .collect();
            let (Some(grants), Ok(manifest)) = (grants, String::from_utf8(chain.bytes().to_vec()))
            else {
                laid.unknown += 1;
                continue;
            };
            let identity = ObjectDigest::from_bytes(*record.image.as_bytes());
            // Many templates stand on one image, and each starts another program from it: the
            // jobs of two checkpoints are one only where they read the same.
            let read = reads_digest(reads);
            let key = format!("hot-image-{identity}-{read:016x}");
            if held.hot.iter().any(|chain| chain.key == key) {
                continue;
            }
            held.hot.push(HotChain {
                key,
                document: identity,
                kind: JobKind::Rootfs,
                job: HotJob::Disk {
                    source: source.to_owned(),
                    manifest,
                    grants,
                    hint: reads
                        .iter()
                        .map(|extent| LogicalExtent {
                            offset: extent.offset,
                            length: extent.length,
                        })
                        .collect(),
                    cap_bytes: 0,
                },
                image: Some(assembly),
            });
            if decoded {
                laid.decoded += 1;
            } else {
                laid.warmed += 1;
            }
        }
        tracing::info!(
            artifact = %held.artifact,
            document = %object.name,
            images = document.images.len(),
            warmed = laid.warmed,
            decoded = laid.decoded,
            unknown = laid.unknown,
            unfit = laid.unfit,
            "a pushed startup checkpoint's image reads are laid out"
        );
        laid
    }

    /// The image-reads document `object`, from the publication store, else fetched by `key`
    /// into it; checked against its name.
    fn image_reads_document(
        &self,
        object: &agentrun_artifact_format::SizedObject,
        key: &str,
    ) -> std::result::Result<agentrun_artifact_format::ImageReads, String> {
        let core = &self.core;
        let ObjectName::Content(digest) = object.name else {
            return Err("the document is not named by its content".to_owned());
        };
        if object.size > agentrun_artifact_format::MAX_IMAGE_READS_BYTES as u64 {
            return Err(format!("the document is {} bytes", object.size));
        }
        let store = publication_store(&core.settings).map_err(|error| error.to_string())?;
        let bytes = match std::fs::read(store.object_path(&object.name)) {
            Ok(bytes) => bytes,
            Err(_) => {
                let staging = core.settings.data_dir.join("decoded").join(
                    agentrun_chains::names::temporary_name("image-reads", "document"),
                );
                let deadline = u64::try_from(core.now_ms()).unwrap_or(0) + 60_000;
                let fetched = std::fs::create_dir_all(&staging)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        core.remote
                            .fetch(
                                &[crate::subsystems::RemoteFile {
                                    digest: key.to_owned(),
                                    size: object.size,
                                    name: "image-reads".to_owned(),
                                    source: None,
                                }],
                                &staging,
                                deadline,
                                None,
                                &FetchPurpose::later_starts(),
                            )
                            .map_err(|error| error.to_string())
                    })
                    .and_then(|_| {
                        std::fs::read(staging.join("image-reads"))
                            .map_err(|error| error.to_string())
                    });
                let _ = std::fs::remove_dir_all(&staging);
                let bytes = fetched?;
                if ObjectDigest::of_bytes(&bytes) != digest {
                    return Err("the fetched document is not the one the root names".to_owned());
                }
                store
                    .write_object(&object.name, &bytes)
                    .map_err(|error| error.to_string())?;
                bytes
            }
        };
        if ObjectDigest::of_bytes(&bytes) != digest {
            return Err("the stored document is not the one the root names".to_owned());
        }
        agentrun_artifact_format::ImageReads::decode(&bytes)
            .map(|frozen| frozen.into_parts().0)
            .map_err(|error| error.to_string())
    }

    /// The startup checkpoints laid out here, replacing the set before; wakes the hydration
    /// pass.
    pub fn hold_startups(&self, held: Vec<HeldStartup>) {
        let hydration = &self.core.hydration;
        hydration.state.lock().held = held;
        self.settle_ready();
        hydration.wake();
    }

    /// The startup checkpoints laid out here.
    pub(crate) fn held_startups(&self) -> Vec<HeldStartup> {
        self.core.hydration.state.lock().held.clone()
    }

    /// A settle laid disks out: the ready checkpoints are found again and the hydration pass
    /// derives its jobs again.
    pub(crate) fn disks_settled(&self) {
        self.settle_ready();
        self.core.hydration.wake();
    }

    /// The held checkpoints whose asked flat forms are settled.
    pub fn ready_startups(&self) -> Vec<ArtifactId> {
        self.core.hydration.state.lock().ready.clone()
    }

    /// What the node holds of each startup checkpoint laid out here, by artifact.
    pub fn startup_holdings(&self) -> Vec<(ArtifactId, crate::entry::holding::StartupHolding)> {
        let core = &self.core;
        let held = core.hydration.state.lock().held.clone();
        let decoded: Vec<bool> = held
            .iter()
            .map(|startup| {
                startup
                    .memory
                    .as_ref()
                    .is_some_and(|memory| decoded_here(core, memory))
            })
            .collect();
        // The hot chains of images the node holds decoded make no job: their starts read the
        // files. Found before the state is locked.
        let images_decoded: Vec<Vec<bool>> = held
            .iter()
            .map(|startup| {
                startup
                    .hot
                    .iter()
                    .map(|chain| image_decoded(core, chain))
                    .collect()
            })
            .collect();
        let state = core.hydration.state.lock();
        held.iter()
            .zip(decoded)
            .zip(images_decoded)
            .map(|((startup, decoded), images_decoded)| {
                let warmed = match startup.level {
                    DistributionLevel::Head | DistributionLevel::Disk => false,
                    DistributionLevel::Hot => startup
                        .hot
                        .iter()
                        .zip(&images_decoded)
                        .filter(|(chain, image_decoded)| {
                            !(decoded && chain.kind == JobKind::Memory || **image_decoded)
                        })
                        .all(|(chain, _)| {
                            state
                                .hot
                                .entries()
                                .iter()
                                .any(|entry| entry.key == chain.key)
                        }),
                    DistributionLevel::Full => {
                        startup.memory.as_ref().is_none_or(|memory| {
                            decoded || state.complete.contains(&format!("memory-{}", memory.chain))
                        }) && startup.disks.iter().all(|disk| {
                            state
                                .complete
                                .contains(&format!("rootfs-{}", disk.whole.document))
                        })
                    }
                };
                (
                    startup.artifact,
                    crate::entry::holding::StartupHolding {
                        warmed,
                        flat_disk: startup.disks.is_empty()
                            || core.disk_settling.laid(startup.artifact),
                        flat_memory: startup.memory.is_none() || decoded,
                    },
                )
            })
            .collect()
    }

    /// How long the hydration thread waits before a pass that began at `began`, at `now`: while
    /// starts are hot, until 250 ms from that beginning; otherwise not at all.
    pub fn hydration_spacing(&self, began: Instant, now: Instant) -> Duration {
        if self.core.hydration.starts_hot(now) {
            HOT_PASS_SPACING.saturating_sub(now.saturating_duration_since(began))
        } else {
            Duration::ZERO
        }
    }

    /// Finds which held checkpoints are ready, logs each that became so, and moves the process's
    /// held and ready checkpoints by what changed.
    fn settle_ready(&self) {
        let core = &self.core;
        let held = core.hydration.state.lock().held.clone();
        let found: Vec<&HeldStartup> = held
            .iter()
            .filter(|startup| {
                startup.ready(
                    |memory| decoded_here(core, memory),
                    core.disk_settling.laid(startup.artifact),
                )
            })
            .collect();
        let ready: Vec<ArtifactId> = found.iter().map(|startup| startup.artifact).collect();
        let mut state = core.hydration.state.lock();
        // A push that replaced the held set meanwhile is settled by its own call.
        if state.held != held {
            return;
        }
        for startup in found
            .iter()
            .filter(|startup| !state.ready.contains(&startup.artifact))
        {
            tracing::info!(
                artifact = %startup.artifact,
                level = ?startup.level,
                memory = startup.memory_chain().map(tracing::field::display),
                "a pushed startup checkpoint is ready"
            );
        }
        let moved = i64::try_from(ready.len()).unwrap_or(i64::MAX)
            - i64::try_from(state.ready.len()).unwrap_or(i64::MAX);
        if moved != 0 {
            METRICS
                .startup_fill_checkpoints
                .with(crate::metrics::StartupFillState::Ready)
                .add(moved);
            METRICS
                .startup_fill_checkpoints
                .with(crate::metrics::StartupFillState::Held)
                .add(-moved);
        }
        state.ready = ready;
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
        let (running, disks) = self.running_jobs();
        let (held, waited, started) = {
            let mut state = core.hydration.state.lock();
            (
                state.held.clone(),
                state.queue.clone(),
                std::mem::take(&mut state.started),
            )
        };
        self.learn_hot();
        self.settle_ready();
        let jobs = queue(
            derive(core, &running, &disks, &held, tenant),
            &waited,
            &started_keys(&started, &running, &disks),
        );
        report.derived = jobs.len();
        let mut waiting: Vec<String> = Vec::new();
        let hot_starts: ahash::AHashMap<&str, &[String]> = held
            .iter()
            .flat_map(|startup| {
                startup
                    .hot
                    .iter()
                    .map(move |chain| (chain.key.as_str(), startup.starts.as_slice()))
            })
            .collect();
        {
            let now = Instant::now();
            let mut state = core.hydration.state.lock();
            state.hot.derived(
                jobs.iter()
                    .filter(|(_, job)| job.hot.is_some())
                    .map(|(_, job)| job.key.as_str()),
                now,
            );
        }
        self.look_at_hot();
        self.sweep_hot();
        let standings = Arc::new(standings(core, &running, &disks, &held, &jobs));
        core.hydration.state.lock().standings = Arc::clone(&standings);
        let running = core.hydration.state.lock().running.clone();
        for RunningFill { key, .. } in running
            .iter()
            .filter(|fill| fill.chain.is_some())
            .filter(|fill| !jobs.iter().any(|(_, job)| job.key == fill.key))
        {
            report.cancelled += 1;
            if let Err(error) = core.remote.cancel_fill(key) {
                tracing::warn!(%error, key, "a fill's cancel failed");
            }
        }
        let dirs = core.chain_object_dirs();
        // An object goes to a filesystem with room: one is enough. What warms the sparse cache is
        // judged by the cache's own.
        let marks = core.settings.disk_watermarks;
        let pressed_at = |dir: &std::path::Path| {
            crate::entry::flat_build::pressed(core.disk.measure(dir), marks)
        };
        let dirs_of_store = &core.settings.hydration_dirs;
        let pressed = !dirs_of_store.is_empty() && dirs_of_store.iter().all(|dir| pressed_at(dir));
        let cache_pressed = (core.settings.sparse_cache_dir.as_deref()).map_or(pressed, pressed_at);
        let now = Instant::now();
        core.hydration
            .state
            .lock()
            .ranged
            .retain(|_, until| *until > now);
        let budget = crate::hydrated::budget(
            &core.settings.hydration_dirs,
            core.settings.hydration_max_bytes,
            core.disk.as_ref(),
        );
        let early = self.early_disks(&disks, &held, now);
        let mut committed = committed(core, &jobs, &standings);
        let mut complete = ahash::AHashSet::new();
        for (chain, mut job) in jobs {
            job.objects.retain(|object| !held_whole(&dirs, object));
            let hot = job.hot.is_some();
            let ranged = hot || job.objects.iter().any(|object| !object.extents.is_empty());
            let held = ranged
                && core
                    .hydration
                    .state
                    .lock()
                    .ranged
                    .get(&job.key)
                    .is_some_and(|until| *until > now);
            if (job.objects.is_empty() && !hot) || held {
                report.complete += 1;
                complete.insert(job.key);
                continue;
            }
            let missing = job.objects.iter().map(missing_bytes).sum::<u64>();
            report.missing_bytes += missing;
            {
                let mut state = core.hydration.state.lock();
                if state.running.iter().any(|fill| fill.key == job.key) {
                    report.running += 1;
                    continue;
                }
                // A chain's jobs share its bitmaps: one fills at a time, so neither finds the
                // other's objects busy.
                let alike = |fill: &&RunningFill| {
                    (fill.kind == JobKind::Memory) == (job.kind == JobKind::Memory)
                };
                let mut waits = |why: &'static str, job: HydrationJob| {
                    report.waiting += 1;
                    report.waiting_memory += usize::from(job.kind == JobKind::Memory);
                    tracing::debug!(key = %job.key, kind = ?job.kind, missing, why, "a hydration job waits");
                    waiting.push(job.key);
                };
                let running = &state.running;
                let why = if if ranged { cache_pressed } else { pressed } {
                    Some("the disk is pressed")
                } else if early.contains(&job.key) {
                    Some("its delay is not over")
                } else if running.iter().filter(alike).count()
                    >= core.settings.hydration_max_fills.max(1)
                {
                    Some("every place of its kind is taken")
                } else if running.iter().any(|fill| fill.chain == Some(chain)) {
                    Some("another job of its chain fills")
                } else if state.retry.get(&job.key).is_some_and(|due| *due > now) {
                    Some("it failed, and its next try is not due")
                } else {
                    None
                };
                if let Some(why) = why {
                    waits(why, job);
                    continue;
                }
                // A hot job must also be allowed: not lost within the hour, not let go as idle
                // unless its template started since, and held already or within the budget.
                if let Some(HotJob::Disk { cap_bytes, .. } | HotJob::Memory { cap_bytes, .. }) =
                    &job.hot
                {
                    let starts = hot_starts.get(job.key.as_str()).copied().unwrap_or(&[]);
                    let admitted = state.hot.admit(
                        &job.key,
                        *cap_bytes,
                        core.settings.hydration_hot_budget_bytes,
                        now,
                        |at| {
                            core.hydration
                                .last_start(starts)
                                .is_some_and(|start| start > at)
                        },
                    );
                    if let Err(refused) = admitted {
                        let why = match refused {
                            crate::hot::Refused::Budget => {
                                METRICS.hot_skipped_for_budget_total.inc();
                                "the hot data has no room for it"
                            }
                            crate::hot::Refused::Lost => "it was lost within the hour",
                            crate::hot::Refused::Idle => "it was let go, and nothing of it started",
                        };
                        waits(why, job);
                        continue;
                    }
                }
                // A job of extents warms the sparse cache and writes nothing into the store; the
                // objects running guests read are beyond the budget.
                let stored = job
                    .objects
                    .iter()
                    .filter(|object| object.extents.is_empty() && !standings.read(&object.name))
                    .fold(0u64, |sum, object| sum.saturating_add(object.size));
                if budget.is_some_and(|budget| committed.saturating_add(stored) > budget) {
                    waits("the store's budget has no room for it", job);
                    report.over_budget += 1;
                    continue;
                }
                committed = committed.saturating_add(stored);
                state.committed.insert(job.key.clone(), stored);
                state.running.push(RunningFill {
                    key: job.key.clone(),
                    chain: Some(chain),
                    kind: job.kind,
                });
            }
            report.started += 1;
            METRICS.hydration_fills.with(filled_kind(job.kind)).inc();
            self.spawn_fill(job);
        }
        self.pull_templates(pressed, &mut report);
        {
            let mut state = core.hydration.state.lock();
            state.queue = waiting;
            state.complete = complete;
        }
        self.keep_hot();
        self.report(&report);
        report
    }

    /// Moves the process's waiting jobs and missing bytes by what this pass changed of this
    /// engine's.
    fn report(&self, report: &HydrationReport) {
        let memory = i64::try_from(report.waiting_memory).unwrap_or(i64::MAX);
        let waiting = i64::try_from(report.waiting).unwrap_or(i64::MAX);
        let waiting = [memory, waiting.saturating_sub(memory)];
        let missing = i64::try_from(report.missing_bytes).unwrap_or(i64::MAX);
        {
            let mut state = self.core.hydration.state.lock();
            let (was_waiting, was_missing) = state.reported;
            let kinds = [FilledKind::Memory, FilledKind::Disk];
            for ((kind, now), was) in kinds.into_iter().zip(waiting).zip(was_waiting) {
                METRICS.hydration_waiting.with(kind).add(now - was);
            }
            METRICS.hydration_missing_bytes.add(missing - was_missing);
            state.reported = (waiting, missing);
        }
        self.report_hot();
    }

    /// Moves the process's hot entries, held bytes and budget by what changed of this engine's.
    fn report_hot(&self) {
        let budget =
            i64::try_from(self.core.settings.hydration_hot_budget_bytes).unwrap_or(i64::MAX);
        let mut state = self.core.hydration.state.lock();
        let now = (
            i64::try_from(state.hot.entries().len()).unwrap_or(i64::MAX),
            i64::try_from(state.hot.held_bytes()).unwrap_or(i64::MAX),
            budget,
            i64::try_from(state.hot.cut_bytes()).unwrap_or(i64::MAX),
        );
        let was = state.hot_reported;
        METRICS.hot_entries.add(now.0 - was.0);
        METRICS.hot_held_bytes.add(now.1 - was.1);
        METRICS.hot_budget_bytes.add(now.2 - was.2);
        METRICS.hot_cut_bytes.add(now.3 - was.3);
        state.hot_reported = now;
    }

    /// Takes in the ledger that the process before this one kept, at the first pass.
    fn learn_hot(&self) {
        let hydration = &self.core.hydration;
        let mut state = hydration.state.lock();
        if state.hot_kept.is_some() {
            return;
        }
        state.hot_kept = Some(Instant::now());
        let path = self.core.settings.data_dir.join(HOT_FILE);
        let read = match std::fs::read(&path) {
            Ok(bytes) => HotLedger::of_kept(&bytes, Clock::now()).map_err(std::io::Error::other),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => Err(error),
        };
        match read {
            Ok((ledger, starts)) => {
                state.hot = ledger;
                hydration.started_before(starts);
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "the ledger of hot entries does not read: what they brought in is left to the cache");
            }
        }
    }

    /// Keeps the ledger for the process after this one: where it changed, and every
    /// [`HOT_KEPT_EVERY`] for the last starts of its entries.
    fn keep_hot(&self) {
        let hydration = &self.core.hydration;
        let kept = {
            let mut state = hydration.state.lock();
            let changed = state.hot.take_changed();
            let old = !state.hot.entries().is_empty()
                && state
                    .hot_kept
                    .is_some_and(|at| at.elapsed() >= HOT_KEPT_EVERY);
            if !changed && !old {
                return;
            }
            state.hot_kept = Some(Instant::now());
            state.hot.kept(Clock::now(), |reference| {
                hydration.last_start(std::slice::from_ref(&reference.to_owned()))
            })
        };
        let path = self.core.settings.data_dir.join(HOT_FILE);
        let staged = path.with_extension("tmp");
        let written = kept.map_err(std::io::Error::other).and_then(|bytes| {
            std::fs::write(&staged, bytes)?;
            std::fs::rename(&staged, &path)
        });
        if let Err(error) = written {
            tracing::warn!(path = %path.display(), %error, "the ledger of hot entries is not kept: a restart forgets them");
        }
    }

    /// Looks, at most every [`LOOK_EVERY`], at what the stores hold of the hot entries: one whose
    /// data went is held no more, and nothing fetches it again for an hour.
    fn look_at_hot(&self) {
        let core = &self.core;
        let Some(cache) = &core.settings.sparse_cache_dir else {
            return;
        };
        let now = Instant::now();
        let named = {
            let mut state = core.hydration.state.lock();
            let looked = |at: Instant| now.saturating_duration_since(at) < LOOK_EVERY;
            if state.hot.entries().is_empty() || state.hot_looked.is_some_and(looked) {
                return;
            }
            state.hot_looked = Some(now);
            state.hot.named()
        };
        let dirs = core.chain_object_dirs();
        let mut found = ahash::AHashMap::with_capacity(named.len());
        for (range, runs) in named {
            if is_whole(&dirs, &range.name, range.size) {
                found.insert(range.name, Here::Whole);
                continue;
            }
            let object = ObjectRef::new(range.name, range.size);
            match agentrun_remote_reads::present_runs(cache, &object, &runs) {
                Ok(present) => {
                    found.insert(range.name, Here::Chunks(present));
                }
                Err(error) => {
                    tracing::warn!(object = %range.name, %error, "what the sparse cache holds of a hot entry is not known");
                }
            }
        }
        let mut state = core.hydration.state.lock();
        for lost in state.hot.looked(&found, now) {
            state.ranged.remove(&lost.key);
            tracing::info!(
                key = %lost.key,
                bytes = lost.bytes,
                here = lost.here,
                "a hot entry is lost: the cache let its data go"
            );
        }
    }

    /// The pass's sweep of the hot entries: lets go each entry no pass derived for ten minutes,
    /// each whose template has not started for `hydration.hot_idle_days`, then the longest
    /// unused beyond `hydration.hot_budget_bytes`, and withdraws their chunks no kept entry
    /// names from the sparse cache.
    fn sweep_hot(&self) {
        let core = &self.core;
        let hydration = &core.hydration;
        let now = Instant::now();
        hydration.forget_starts(now, core.settings.hydration_hot_idle);
        let (gone, again) = {
            let mut state = hydration.state.lock();
            let gone = state.hot.sweep(
                now,
                core.settings.hydration_hot_budget_bytes,
                core.settings.hydration_hot_idle,
                |starts| hydration.last_start(starts),
            );
            // An entry kept by now may name some of it.
            let again = std::mem::take(&mut state.unforgotten);
            (gone, state.hot.unnamed(&again))
        };
        METRICS.hot_reclaimed_bytes_total.add(self.forget(again));
        for let_go in gone {
            METRICS
                .hot_let_go_bytes_total
                .with(let_go.why)
                .add(let_go.bytes);
            let reclaimed = self.forget(let_go.withdraw);
            METRICS.hot_reclaimed_bytes_total.add(reclaimed);
            tracing::info!(
                key = %let_go.key,
                why = ?let_go.why,
                bytes = let_go.bytes,
                reclaimed,
                "a hot entry is let go"
            );
        }
    }

    /// Has the remote process let go of `ranges`, at the next pass again where it does not now;
    /// answers the bytes that the disk has back.
    fn forget(&self, ranges: Vec<HotRange>) -> u64 {
        if ranges.is_empty() {
            return 0;
        }
        let asked = ForgetRanges {
            version: RecordVersion::CURRENT,
            ranges,
        };
        match self.core.remote.forget(&asked) {
            Ok(reclaimed) => reclaimed,
            Err(error) => {
                tracing::warn!(%error, "the chunks of hot entries that are gone stay for now");
                let mut state = self.core.hydration.state.lock();
                state.unforgotten.extend(asked.ranges);
                0
            }
        }
    }

    /// Records the hot fill of `key` in the ledger; answers whether it finished.
    fn hot_filled(&self, key: &str, outcome: &HotOutcome) -> bool {
        let hydration = &self.core.hydration;
        METRICS
            .hydration_filled_bytes_total
            .add(outcome.fetched_bytes);
        METRICS.hydration_cached_bytes_total.add(outcome.held_bytes);
        {
            let mut state = hydration.state.lock();
            let starts = state
                .held
                .iter()
                .find(|startup| startup.hot.iter().any(|chain| chain.key == key))
                .map(|startup| startup.starts.clone())
                .unwrap_or_default();
            let known = state.hot.entries().iter().any(|entry| entry.key == key);
            // A fill that failed part way records what it brought in only where the ledger held
            // nothing of it.
            if outcome.failure.is_none() || (!known && !outcome.ranges.is_empty()) {
                state.hot.filled(key, starts, outcome, Instant::now());
            }
        }
        self.report_hot();
        let ranges = outcome.ranges.len();
        match &outcome.failure {
            None => tracing::info!(
                key,
                ranges,
                held_bytes = outcome.held_bytes,
                fetched_bytes = outcome.fetched_bytes,
                cut_bytes = outcome.cut_bytes,
                "a hot fill ended"
            ),
            Some(failure) => tracing::warn!(
                key,
                ranges,
                fetched_bytes = outcome.fetched_bytes,
                %failure,
                "a hot fill failed"
            ),
        }
        outcome.failure.is_none()
    }

    /// The chains the runs on backings read, each with its run's tenant: the memory chain of
    /// each run on a memory device and the disk chain of each root device; none where
    /// `hydration.automatic` is off. A chain that does not decode, or names an object the root
    /// grants no copy of, makes no job.
    fn running_jobs(&self) -> (Running<HeldChain>, Running<HeldDisk>) {
        let core = &self.core;
        let runs = core.assembly.running_closures();
        let (mut known_chains, mut known_disks) = {
            let mut state = core.hydration.state.lock();
            (
                std::mem::take(&mut state.chains),
                std::mem::take(&mut state.disks),
            )
        };
        let (mut kept_chains, mut kept_disks) = (ahash::AHashMap::new(), ahash::AHashMap::new());
        let (mut chains, mut disks) = (Vec::new(), Vec::new());
        for run in runs {
            let sandbox = run.sandbox;
            let closure = &run.closure;
            if let (Some(served), Some(from)) = (closure.memory.as_ref(), run.memory) {
                let key = (served.document, closure.source.clone(), from);
                let held = cached(&mut known_chains, &kept_chains, &key, || {
                    running_chain(sandbox, closure, from)
                });
                match held {
                    Ok(held) => {
                        kept_chains.insert(key, Arc::clone(&held));
                        chains.push((sandbox, held));
                    }
                    Err(error) => {
                        tracing::debug!(%sandbox, %error, "a running chain makes no hydration job");
                    }
                }
            }
            for disk in closure
                .disks
                .iter()
                .filter(|disk| run.drives.contains(&disk.drive))
            {
                let key = (disk.chain.document, closure.source.clone());
                let held = cached(&mut known_disks, &kept_disks, &key, || {
                    held_disk(closure, disk)
                });
                match held {
                    Ok(held) => {
                        kept_disks.insert(key, Arc::clone(&held));
                        disks.push((sandbox, held));
                    }
                    Err(error) => {
                        tracing::debug!(%sandbox, drive = disk.drive, %error, "a running disk chain makes no hydration job");
                    }
                }
            }
        }
        {
            let mut state = core.hydration.state.lock();
            state.chains = kept_chains;
            state.disks = kept_disks;
        }
        (chains, disks)
    }

    /// The keys of the jobs of running guests' disks that wait at `now`: a pass first saw the
    /// disk run less than `hydration.disk_delay_secs` ago, and no held checkpoint asks for it
    /// whole.
    fn early_disks(
        &self,
        disks: &Running<HeldDisk>,
        held: &[HeldStartup],
        now: Instant,
    ) -> ahash::AHashSet<String> {
        let delay = self.core.settings.hydration_disk_delay;
        let mut state = self.core.hydration.state.lock();
        let since = &mut state.disks_since;
        since.retain(|document, _| disks.iter().any(|(_, disk)| disk.document == *document));
        let asked = |document: ObjectDigest| {
            held.iter()
                .filter(|startup| {
                    matches!(
                        startup.level,
                        DistributionLevel::Disk | DistributionLevel::Full
                    )
                })
                .flat_map(|startup| &startup.disks)
                .any(|disk| disk.whole.document == document)
        };
        disks
            .iter()
            .filter(|(_, disk)| {
                let since = *since.entry(disk.document).or_insert(now);
                now.saturating_duration_since(since) < delay && !asked(disk.document)
            })
            .map(|(_, disk)| format!("rootfs-{}", disk.document))
            .collect()
    }

    /// Sweeps the hydration store to its budget, keeping what the last pass found kept and what
    /// a maintenance job pins.
    pub fn sweep_hydration(&self) -> crate::hydrated::Evicted {
        let core = &self.core;
        let Some(budget) = crate::hydrated::budget(
            &core.settings.hydration_dirs,
            core.settings.hydration_max_bytes,
            core.disk.as_ref(),
        ) else {
            return crate::hydrated::Evicted::default();
        };
        let standings = Arc::clone(&core.hydration.state.lock().standings);
        let ledger = &core.ledger;
        let evicted =
            crate::hydrated::sweep(&core.settings.hydration_dirs, &standings, budget, &|name| {
                ledger.pinned(name)
            });
        if evicted.objects > 0 || evicted.staged > 0 {
            tracing::info!(
                objects = evicted.objects,
                staged = evicted.staged,
                in_use = evicted.in_use,
                bytes = evicted.bytes,
                budget,
                "the hydration store is swept to its budget"
            );
        }
        evicted
    }

    /// The disk guard's step over the hydration store: objects of `standing` on a pressed
    /// filesystem.
    pub(crate) fn guard_hydration(
        &self,
        standing: crate::hydrated::Standing,
    ) -> crate::hydrated::Evicted {
        let core = &self.core;
        let standings = Arc::clone(&core.hydration.state.lock().standings);
        let ledger = &core.ledger;
        crate::hydrated::guard(
            &core.settings.hydration_dirs,
            &standings,
            standing,
            core.disk.as_ref(),
            core.settings.disk_watermarks,
            &|name| ledger.pinned(name),
        )
    }

    /// The disk guard's step for the sparse chunk cache, which evicts the entries that no reader
    /// holds, least recently used first. Every [`SPARSE_SWEEP`] the cache comes down to its budget
    /// (`remote_block.sparse_cache_max_bytes`), beside the hot entries, which have one of their
    /// own. Where its filesystem is above `capacity.disk.evict_above`, it gives up what brings that
    /// back toward `capacity.disk.evict_to`, the hot entries last. Answers the entries and bytes
    /// evicted.
    pub(crate) fn guard_sparse(&self) -> (u64, u64) {
        let core = &self.core;
        let Some(dir) = &core.settings.sparse_cache_dir else {
            return (0, 0);
        };
        let budget = self.sparse_sweep_due().then(|| {
            let most = core.settings.sparse_cache_max_bytes;
            crate::hydrated::sparse_budget(dir, most, core.disk.as_ref())
        });
        let need = core
            .disk
            .measure(dir)
            .and_then(|reading| crate::flat::eviction_need(reading, core.settings.disk_watermarks));
        let budget = budget.flatten();
        if budget.is_none() && need.is_none() {
            return (0, 0);
        }
        let hot: ahash::AHashSet<String> = {
            let named = core.hydration.state.lock().hot.named();
            named
                .iter()
                .map(|(range, _)| range.name.to_string())
                .collect()
        };
        let is_hot = |name: &str| hot.contains(name);
        let swept = budget.map(|most| agentrun_remote_reads::evict_over(dir, most, &is_hot));
        let relieved = need.map(|need| agentrun_remote_reads::evict_oldest(dir, need, &is_hot));
        let mut evicted = (0, 0);
        for report in [swept, relieved].into_iter().flatten() {
            match report {
                Ok(report) => {
                    (METRICS.sparse_held_bytes)
                        .set(i64::try_from(report.in_use_bytes).unwrap_or(i64::MAX));
                    if report.evicted > 0 || report.in_use > 0 || report.failed > 0 {
                        tracing::info!(
                            evicted = report.evicted,
                            evicted_bytes = report.evicted_bytes,
                            in_use = report.in_use,
                            in_use_bytes = report.in_use_bytes,
                            failed = report.failed,
                            budget,
                            need,
                            "the disk guard evicted sparse chunks"
                        );
                    }
                    evicted.0 += report.evicted;
                    evicted.1 += report.evicted_bytes;
                }
                Err(error) => {
                    tracing::warn!(
                        dir = %dir.display(),
                        %error,
                        "the sparse chunk cache was not evicted from"
                    );
                }
            }
        }
        evicted
    }

    /// Whether the sparse cache's budget is due to be looked at, which it is once then.
    fn sparse_sweep_due(&self) -> bool {
        let now = Instant::now();
        let mut state = self.core.hydration.state.lock();
        let swept = |at: Instant| now.saturating_duration_since(at) < SPARSE_SWEEP;
        let is_due = !state.sparse_swept.is_some_and(swept);
        if is_due {
            state.sparse_swept = Some(now);
        }
        is_due
    }

    /// Starts the pulls of the templates left to the loop, each once
    /// `hydration.disk_delay_secs` passed since the first restore that asked: after the disks'
    /// jobs, and within their number of fills. One that a start pulled meanwhile is dropped.
    fn pull_templates(&self, pressed: bool, report: &mut HydrationReport) {
        let core = &self.core;
        let asked: Vec<String> = {
            let state = core.hydration.state.lock();
            let references = state.templates.iter();
            references
                .map(|wanted| wanted.pull.template.reference.clone())
                .collect()
        };
        if asked.is_empty() {
            return;
        }
        let held: Vec<String> = (asked.into_iter())
            .filter(|reference| self.holds_template(reference))
            .collect();
        let now = Instant::now();
        let delay = core.settings.hydration_disk_delay;
        let most = core.settings.hydration_max_fills.max(1);
        let mut due = Vec::new();
        {
            let mut state = core.hydration.state.lock();
            let HydrationState {
                templates,
                running,
                retry,
                ..
            } = &mut *state;
            templates.retain(|wanted| !held.contains(&wanted.pull.template.reference));
            for wanted in templates.iter() {
                let key = wanted.key();
                if running.iter().any(|fill| fill.key == key) {
                    report.running += 1;
                    continue;
                }
                let disks = running.iter().filter(|fill| fill.kind != JobKind::Memory);
                if pressed
                    || now.saturating_duration_since(wanted.since) < delay
                    || disks.count() >= most
                    || retry.get(&key).is_some_and(|due| *due > now)
                {
                    report.waiting += 1;
                    continue;
                }
                running.push(RunningFill {
                    key,
                    chain: None,
                    kind: JobKind::Rootfs,
                });
                due.push(wanted.clone());
            }
        }
        for wanted in due {
            report.started += 1;
            METRICS.hydration_fills.with(FilledKind::Disk).inc();
            let engine = self.clone();
            let key = wanted.key();
            let spawned = std::thread::Builder::new()
                .name("template-pull".to_owned())
                .spawn(move || engine.run_pull(&wanted));
            if let Err(error) = spawned {
                tracing::warn!(%error, key, "a template's pull did not start");
                self.fill_ended(&key, false, None);
            }
        }
    }

    /// Pulls a template left to the loop. One that fails is tried again as a fill is, and after
    /// [`PULL_TRIES`] left to the template's next start.
    fn run_pull(&self, wanted: &WantedTemplate) {
        let template = &wanted.pull.template.reference;
        let started = Instant::now();
        let key = wanted.key();
        let mut ending = Ending::of(self, &key);
        let pulled = self.pull_wanted(&wanted.pull, wanted.budget);
        match &pulled {
            Ok(()) => tracing::info!(
                %template,
                took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "a template that restores map from served devices is held whole"
            ),
            Err(error) => tracing::warn!(
                %template,
                %error,
                "a template that restores map from served devices was not pulled"
            ),
        }
        {
            let mut state = self.core.hydration.state.lock();
            state.templates.retain_mut(|known| {
                if known.pull.template.reference != *template {
                    return true;
                }
                known.failures += 1;
                pulled.is_err() && known.failures < PULL_TRIES
            });
        }
        ending.finished = pulled.is_ok();
        drop(ending);
        let mut state = self.core.hydration.state.lock();
        if !state.templates.iter().any(|known| known.key() == key) {
            state.retry.remove(&key);
        }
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
            self.fill_ended(&key, false, None);
        }
    }

    fn run_fill(&self, job: &HydrationJob) {
        let mut ending = Ending::of(self, &job.key);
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
                let size = |name: ObjectName| {
                    job.objects
                        .iter()
                        .find(|asked| asked.name == name)
                        .map_or(0, |asked| asked.size)
                };
                let filled_bytes: u64 = outcome
                    .objects
                    .iter()
                    .filter(|object| matches!(object.fate, Fate::Filled))
                    .map(|object| size(object.name))
                    .sum();
                let warmed_bytes: u64 = outcome
                    .objects
                    .iter()
                    .map(|object| match object.fate {
                        Fate::Warmed { fetched_bytes } => fetched_bytes,
                        _ => 0,
                    })
                    .sum();
                let cached_bytes: u64 = outcome
                    .objects
                    .iter()
                    .filter(|object| matches!(object.fate, Fate::Held))
                    .map(|object| size(object.name))
                    .sum();
                METRICS
                    .hydration_filled_bytes_total
                    .add(filled_bytes + warmed_bytes);
                METRICS.hydration_cached_bytes_total.add(cached_bytes);
                let filled = count(|fate| matches!(fate, Fate::Filled));
                let held = count(|fate| matches!(fate, Fate::Held));
                let warmed = count(|fate| matches!(fate, Fate::Warmed { .. }));
                let unfinished = job.objects.len().saturating_sub(filled + held + warmed);
                tracing::info!(
                    key = %job.key,
                    objects = job.objects.len(),
                    filled,
                    held,
                    warmed,
                    unfinished,
                    filled_bytes,
                    warmed_bytes,
                    cached_bytes,
                    took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "a hydration fill ended"
                );
                let hot = match (&job.hot, &outcome.hot) {
                    (None, _) => true,
                    (Some(_), Some(hot)) => self.hot_filled(&job.key, hot),
                    (Some(_), None) => {
                        tracing::warn!(key = %job.key, "a hot fill answered no hot outcome");
                        false
                    }
                };
                unfinished == 0 && hot
            }
            Err(error) => {
                tracing::warn!(key = %job.key, %error, "a hydration fill failed");
                false
            }
        };
        ending.finished = finished;
        ending.held_for = if job.hot.is_some() {
            Some(HOT_HELD)
        } else if job.objects.iter().any(|object| !object.extents.is_empty()) {
            Some(HEAD_HELD)
        } else {
            None
        };
    }

    /// The end of the fill of `key`: one that finished and warmed ranges counts as held for
    /// `held_for`; one that did not waits 30 s before its job runs again.
    fn fill_ended(&self, key: &str, finished: bool, held_for: Option<Duration>) {
        let hydration = &self.core.hydration;
        if !finished {
            METRICS.hydration_failed_total.inc();
        }
        {
            let mut state = hydration.state.lock();
            for ended in state.running.extract_if(.., |fill| fill.key == key) {
                METRICS.hydration_fills.with(filled_kind(ended.kind)).dec();
            }
            state.committed.remove(key);
            if finished {
                state.retry.remove(key);
                if let Some(held_for) = held_for {
                    state
                        .ranged
                        .insert(key.to_owned(), Instant::now() + held_for);
                }
            } else {
                state
                    .retry
                    .insert(key.to_owned(), Instant::now() + FILL_RETRY);
            }
        }
        hydration.wake();
        if finished {
            self.core.flats.nudge();
        }
    }

    /// Whether the head job of the overlay image of `assembly`, of a template held at its head,
    /// finished within the span a head job counts as held.
    pub(crate) fn image_head_held(&self, assembly: &[u8; 32]) -> bool {
        let key = image_head_key(assembly);
        self.core
            .hydration
            .state
            .lock()
            .ranged
            .get(&key)
            .is_some_and(|until| *until > Instant::now())
    }

    /// The remote process serves after it did not: what failed meanwhile is tried now, and waits
    /// no longer for its time.
    pub fn remote_serves(&self) {
        self.core.disk_settling.retry_now();
        self.core.hydration.state.lock().retry.clear();
        self.core.hydration.wake();
    }

    /// Wakes the next hydration pass.
    pub fn wake_hydration(&self) {
        self.core.hydration.wake();
    }

    /// Waits until a held set, a fill's end or `period` wakes the next pass; answers whether
    /// something woke it.
    pub fn wait_hydration(&self, period: Duration) -> bool {
        self.core.hydration.wait(period)
    }
}

/// The jobs, each once by key with the document of the chain it fills: each running memory
/// chain's whole job and each running disk chain's job, read for its run's tenant, then the held
/// checkpoints' head and whole-chain jobs in the set's order, then the head jobs of the images
/// of the templates held at their head, then the checkpoints' hot jobs, read for the node's own
/// `tenant` (and for the checkpoint each fills).
fn derive<D: Driver + 'static>(
    core: &Core<D>,
    running: &Running<HeldChain>,
    disks: &Running<HeldDisk>,
    held: &[HeldStartup],
    tenant: TenantId,
) -> Vec<(ObjectDigest, HydrationJob)> {
    let mut jobs: Vec<(ObjectDigest, HydrationJob)> = Vec::new();
    let mut push_job = |document: ObjectDigest, job: HydrationJob| {
        if !jobs.iter().any(|(_, known)| known.key == job.key) {
            jobs.push((document, job));
        }
    };
    let mut push = |document: ObjectDigest,
                    key: String,
                    kind: JobKind,
                    (tenant, artifact): (TenantId, Option<ArtifactId>),
                    objects: Vec<JobObject>| {
        push_job(
            document,
            HydrationJob {
                version: RecordVersion::CURRENT,
                key,
                kind,
                tenant_id: tenant,
                artifact,
                objects,
                hot: None,
            },
        );
    };
    let document = |chain: ChainIdentity| ObjectDigest::from_bytes(*chain.as_bytes());
    // A running guest's chains are left to their origins where hydration is not automatic.
    let (running, disks) = if core.settings.hydration_automatic {
        (running.as_slice(), disks.as_slice())
    } else {
        (&[][..], &[][..])
    };
    for (sandbox, memory) in running {
        if decoded_here(core, memory) {
            continue;
        }
        push(
            document(memory.chain),
            memory.key(),
            JobKind::Memory,
            (sandbox.tenant(), None),
            memory.whole(),
        );
    }
    for (sandbox, disk) in disks {
        push(
            disk.document,
            format!("rootfs-{}", disk.document),
            JobKind::Rootfs,
            (sandbox.tenant(), None),
            disk.objects.clone(),
        );
    }
    for startup in held {
        let Some(memory) = &startup.memory else {
            continue;
        };
        if decoded_here(core, memory) {
            continue;
        }
        push(
            document(memory.chain),
            format!("memory-head-{}", memory.chain),
            JobKind::Memory,
            (tenant, Some(startup.artifact)),
            memory.head.clone(),
        );
        if startup.level == DistributionLevel::Full {
            push(
                document(memory.chain),
                memory.key(),
                JobKind::Memory,
                (tenant, Some(startup.artifact)),
                memory.whole(),
            );
        }
    }
    // Every held checkpoint's memory jobs first, then their disk jobs; disks laid out here make
    // none.
    for startup in held
        .iter()
        .filter(|startup| !core.disk_settling.laid(startup.artifact))
    {
        for disk in &startup.disks {
            if !disk.head.is_empty() {
                push(
                    disk.whole.document,
                    format!("rootfs-head-{}", disk.whole.document),
                    JobKind::Rootfs,
                    (tenant, Some(startup.artifact)),
                    disk.head.clone(),
                );
            }
            if matches!(
                startup.level,
                DistributionLevel::Disk | DistributionLevel::Full
            ) {
                push(
                    disk.whole.document,
                    format!("rootfs-{}", disk.whole.document),
                    JobKind::Rootfs,
                    (tenant, Some(startup.artifact)),
                    disk.whole.objects.clone(),
                );
            }
        }
    }
    // Then the head jobs of the templates held at their head.
    for (document, job) in template_head_jobs(
        &core.settings.data_dir,
        &core.settings.shard_dirs(),
        &core.assembly.template_heads(),
        tenant,
    ) {
        push_job(document, job);
    }
    // Then the hot jobs of the checkpoints held `hot`; a memory chain decoded here plays back
    // from its flat image and makes none.
    for startup in held
        .iter()
        .filter(|startup| startup.level == DistributionLevel::Hot)
    {
        let decoded = startup
            .memory
            .as_ref()
            .is_some_and(|memory| decoded_here(core, memory));
        for chain in &startup.hot {
            if decoded && chain.kind == JobKind::Memory || image_decoded(core, chain) {
                continue;
            }
            let mut job = chain.job.clone();
            match &mut job {
                HotJob::Disk { cap_bytes, .. } | HotJob::Memory { cap_bytes, .. } => {
                    *cap_bytes = if chain.image.is_some() {
                        core.settings.hydration_hot_image_cap_bytes
                    } else if chain.kind == JobKind::Memory {
                        core.settings.hydration_hot_memory_cap_bytes
                    } else {
                        core.settings.hydration_hot_disk_cap_bytes
                    };
                }
            }
            push_job(
                chain.document,
                HydrationJob {
                    version: RecordVersion::CURRENT,
                    key: chain.key.clone(),
                    kind: chain.kind,
                    tenant_id: tenant,
                    artifact: Some(startup.artifact),
                    objects: Vec::new(),
                    hot: Some(job),
                },
            );
        }
    }
    jobs
}

/// Whether `chain` warms an overlay image the node holds decoded: its starts read the file.
fn image_decoded<D: Driver + 'static>(core: &Core<D>, chain: &HotChain) -> bool {
    chain
        .image
        .is_some_and(|assembly| image_held(core, &assembly))
}

/// The directory that the closure of the pushed checkpoint whose memory chain is `chain` comes in;
/// none where no push names one that the node would fetch.
pub(crate) fn pushed_closure<D: Driver + 'static>(
    core: &Core<D>,
    chain: ChainIdentity,
) -> Option<std::path::PathBuf> {
    let known = {
        let state = core.hydration.state.lock();
        let held = (state.held.iter()).find(|held| held.memory_chain() == Some(chain))?;
        Arc::clone(held.closure.as_ref()?)
    };
    Some(known.directory(core))
}

/// Whether a data directory of the node holds the image of `assembly` decoded.
fn image_held<D: Driver + 'static>(core: &Core<D>, assembly: &[u8; 32]) -> bool {
    crate::subsystems::chain_documents::held_image(&core.settings.shard_dirs(), assembly).is_some()
}

/// The chains running guests read, each with its run's sandbox.
type Running<T> = Vec<(SandboxId, Arc<T>)>;

/// The keys of the jobs of `started`'s running chains, in start order.
fn started_keys(
    started: &[SandboxId],
    running: &Running<HeldChain>,
    disks: &Running<HeldDisk>,
) -> Vec<String> {
    let mut keys = Vec::new();
    for sandbox in started {
        for (_, memory) in running.iter().filter(|(of, _)| of == sandbox) {
            keys.push(memory.key());
        }
        for (_, disk) in disks.iter().filter(|(of, _)| of == sandbox) {
            keys.push(format!("rootfs-{}", disk.document));
        }
    }
    keys
}

/// `jobs` in queue order: those of `waited` in their places, then those of `started` in theirs,
/// then the rest in derivation order. A key no job has is passed over.
fn queue<T>(
    jobs: Vec<(T, HydrationJob)>,
    waited: &[String],
    started: &[String],
) -> Vec<(T, HydrationJob)> {
    let mut rest: Vec<Option<(T, HydrationJob)>> = jobs.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(rest.len());
    for key in waited.iter().chain(started) {
        if let Some(job) = rest
            .iter_mut()
            .find(|job| job.as_ref().is_some_and(|(_, job)| &job.key == key))
            .and_then(Option::take)
        {
            out.push(job);
        }
    }
    out.extend(rest.into_iter().flatten());
    out
}

/// The bytes `object` brings: its extents, or the whole object.
fn missing_bytes(object: &JobObject) -> u64 {
    if object.extents.is_empty() {
        object.size
    } else {
        object
            .extents
            .iter()
            .fold(0u64, |sum, extent| sum.saturating_add(extent.length))
    }
}

/// What the store's budget already holds for the pass: the bytes the hydration store holds
/// whole of every whole-object job's objects that no running guest reads, each once, and what
/// the fills that run commit.
fn committed<D: Driver + 'static>(
    core: &Core<D>,
    jobs: &[(ObjectDigest, HydrationJob)],
    standings: &Standings,
) -> u64 {
    let dirs = &core.settings.hydration_dirs;
    let mut counted: ahash::AHashSet<ObjectName> = ahash::AHashSet::new();
    let mut held = 0u64;
    for (_, job) in jobs {
        if job.objects.iter().any(|object| !object.extents.is_empty()) {
            continue;
        }
        for object in &job.objects {
            if !standings.read(&object.name)
                && counted.insert(object.name)
                && held_whole(dirs, object)
            {
                held = held.saturating_add(object.size);
            }
        }
    }
    let running = core
        .hydration
        .state
        .lock()
        .committed
        .values()
        .fold(0u64, |sum, bytes| sum.saturating_add(*bytes));
    held.saturating_add(running)
}

/// The standings of the store's objects this pass finds: kept where a derived job names them or
/// a running guest reads them, read where a running guest does, redundant where they belong to
/// a held checkpoint's memory chain decoded here.
fn standings<D: Driver + 'static>(
    core: &Core<D>,
    running: &Running<HeldChain>,
    disks: &Running<HeldDisk>,
    held: &[HeldStartup],
    jobs: &[(ObjectDigest, HydrationJob)],
) -> Standings {
    let mut read: ahash::AHashSet<ObjectName> = ahash::AHashSet::new();
    for (_, memory) in running {
        read.extend(memory.whole().iter().map(|object| object.name));
    }
    for (_, disk) in disks {
        read.extend(disk.objects.iter().map(|object| object.name));
    }
    let kept: ahash::AHashSet<ObjectName> = jobs
        .iter()
        .flat_map(|(_, job)| job.objects.iter().map(|object| object.name))
        .collect();
    let mut redundant: ahash::AHashSet<ObjectName> = ahash::AHashSet::new();
    for memory in held.iter().filter_map(|startup| startup.memory.as_ref()) {
        if decoded_here(core, memory) {
            redundant.extend(memory.whole().iter().map(|object| object.name));
        }
    }
    Standings::new(kept, read, redundant)
}

/// A disk chain a running guest's root device serves, and the objects its job fills.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldDisk {
    /// The chain's document.
    document: ObjectDigest,
    /// Its layers, in chain order.
    objects: Vec<JobObject>,
}

/// What `known` held of `key` last pass, or `kept` holds of it this pass, else `read`.
fn cached<K: Eq + std::hash::Hash, T>(
    known: &mut ahash::AHashMap<K, Arc<T>>,
    kept: &ahash::AHashMap<K, Arc<T>>,
    key: &K,
    read: impl FnOnce() -> Result<T>,
) -> Result<Arc<T>> {
    match known.remove(key).or_else(|| kept.get(key).cloned()) {
        Some(held) => Ok(held),
        None => read().map(Arc::new),
    }
}

/// The disk chain `disk` of `closure`: its layers in chain order, read by the closure's source
/// under the copies its root grants.
fn held_disk(closure: &ServedClosure, disk: &ServedDisk) -> Result<HeldDisk> {
    disk_objects(closure, disk).map(|(whole, _)| whole)
}

/// The disk chain `disk` of `closure`, read by the closure's source under the copies its root
/// grants: its layers in chain order, and the bootstrap extents its document does not carry,
/// by object in the order the document first names them.
fn disk_objects(closure: &ServedClosure, disk: &ServedDisk) -> Result<(HeldDisk, Vec<JobObject>)> {
    let frozen = DiskChainDocument::decode(disk.chain.manifest.as_bytes()).map_err(|error| {
        EngineError::invalid(format!(
            "the disk chain of drive {} does not decode: {error}",
            disk.drive
        ))
    })?;
    let (objects, head) = layer_objects(
        frozen.document(),
        &closure.source,
        &closure.grants,
        &format_args!("drive {}", disk.drive),
    )?;
    Ok((
        HeldDisk {
            document: disk.chain.document,
            objects,
        },
        head,
    ))
}

/// The objects of the disk chain `document` (of `what`) read by `source` under the copies
/// `grants` names: its layers in chain order, and the bootstrap extents it does not carry inline,
/// by object in the order the document first names them.
fn layer_objects(
    document: &DiskChainDocument,
    source: &str,
    grants: &[Grant],
    what: &dyn std::fmt::Display,
) -> Result<(Vec<JobObject>, Vec<JobObject>)> {
    let mut objects: Vec<JobObject> = Vec::new();
    for layer in &document.lowers {
        let object = job_object(&layer.name, layer.encoded_size, source, grants)?;
        if !objects.iter().any(|known| known.name == object.name) {
            objects.push(object);
        }
    }
    let mut head: Vec<JobObject> = Vec::new();
    for bootstrap in document
        .bootstrap
        .iter()
        .filter(|bootstrap| bootstrap.bytes.is_none())
    {
        let extent = LogicalExtent {
            offset: bootstrap.extent.offset,
            length: bootstrap.extent.length,
        };
        let name = bootstrap.object;
        if let Some(known) = head.iter_mut().find(|known| known.name == name) {
            known.extents.push(extent);
            continue;
        }
        let whole = objects
            .iter()
            .find(|object| object.name == name)
            .ok_or_else(|| {
                EngineError::invalid(format!(
                    "the disk chain of {what} bootstraps from {name}, which is none of its layers"
                ))
            })?;
        head.push(JobObject {
            extents: vec![extent],
            ..whole.clone()
        });
    }
    Ok((objects, head))
}

/// The key of the head job of the overlay image of `assembly`, of a template held at its head.
pub(crate) fn image_head_key(assembly: &[u8; 32]) -> String {
    format!("image-head-{}", ObjectDigest::from_bytes(*assembly))
}

/// The head jobs of the templates `heads` the node holds at their head, read for `tenant`: each
/// image that no data directory of `decoded_in` holds decoded warms the bootstrap extents its
/// document does not carry inline; an image of the overlay's metadata, which every lookup of the
/// root reads, is held whole. An image whose chain the node was not told, or whose objects the push
/// names no copy of, makes none.
fn template_head_jobs(
    data_dir: &std::path::Path,
    decoded_in: &[std::path::PathBuf],
    heads: &[crate::subsystems::TemplateHeadRecord],
    tenant: TenantId,
) -> Vec<(ObjectDigest, HydrationJob)> {
    use crate::subsystems::chain_documents;
    let mut jobs = Vec::new();
    for held in heads {
        let artifact = ArtifactId::parse(&held.template.reference).ok();
        let grants: Vec<Grant> = held
            .head
            .copies
            .iter()
            .filter_map(|(blob, copy)| {
                Some(Grant {
                    blob: blob.clone(),
                    copy: agentrun_identity::CopyId::parse(copy).ok()?,
                })
            })
            .collect();
        for text in &held.head.images {
            let Some(assembly) = chain_documents::assembly_bytes(text) else {
                continue;
            };
            if chain_documents::held_image(decoded_in, &assembly).is_some() {
                continue;
            }
            let Some(chain) = chain_documents::told(data_dir, &assembly) else {
                continue;
            };
            let document = chain.document();
            let objects = match layer_objects(
                document,
                &held.head.source,
                &grants,
                &format_args!("image {text}"),
            ) {
                Ok((whole, _)) if matches!(document.root, RootRole::OverlayMetadata { .. }) => {
                    whole
                }
                Ok((_, head)) => head,
                Err(error) => {
                    tracing::debug!(template = %held.template.reference, image = %text, %error, "an image of a template held at its head makes no head job");
                    continue;
                }
            };
            if objects.is_empty() {
                continue;
            }
            jobs.push((
                ObjectDigest::of_bytes(chain.bytes()),
                HydrationJob {
                    version: RecordVersion::CURRENT,
                    key: image_head_key(&assembly),
                    kind: JobKind::Rootfs,
                    tenant_id: tenant,
                    artifact,
                    objects,
                    hot: None,
                },
            ));
        }
    }
    jobs
}

impl HeldChain {
    /// The key of the job that fills it: a run over a decoded base asks for less than the chain.
    fn key(&self) -> String {
        match self.from {
            0 => format!("memory-{}", self.chain),
            from => format!("memory-{}-from-{from}", self.chain),
        }
    }

    /// The whole chain's objects: the head objects, then the data newest first.
    fn whole(&self) -> Vec<JobObject> {
        let mut objects = self.head.clone();
        for object in &self.data {
            if !objects.iter().any(|known| known.name == object.name) {
                objects.push(object.clone());
            }
        }
        objects
    }
}

/// The chain the memory device of `sandbox`'s run serves from `closure`, with the data of its
/// generations from `from` on.
fn running_chain(sandbox: SandboxId, closure: &ServedClosure, from: usize) -> Result<HeldChain> {
    let Some(served) = &closure.memory else {
        return Err(EngineError::invalid(format!(
            "the closure {sandbox} runs on serves no memory"
        )));
    };
    let frozen = MemoryChainDocument::decode(served.manifest.as_bytes()).map_err(|error| {
        EngineError::invalid(format!(
            "the memory chain {sandbox} runs on does not decode: {error}"
        ))
    })?;
    let identity = frozen.identity();
    if *identity.as_bytes() != *served.document.as_bytes() {
        return Err(EngineError::invalid(format!(
            "the memory chain {sandbox} runs on names {} and holds another document",
            served.document
        )));
    }
    held_chain(
        identity,
        frozen.document(),
        from,
        &closure.source,
        &closure.grants,
    )
}

/// Whether a flat image of the whole chain is offered here: its objects are redundant.
fn decoded_here<D: Driver + 'static>(core: &Core<D>, memory: &HeldChain) -> bool {
    core.flat
        .offer(&memory.generations)
        .is_some_and(|offer| offer.generations == memory.generations.len())
}

/// Whether one of `dirs` holds `object` whole.
fn held_whole(dirs: &[std::path::PathBuf], object: &JobObject) -> bool {
    is_whole(dirs, &object.name, object.size)
}

/// Whether one of `dirs` holds the object `name` of `size` bytes whole.
fn is_whole(dirs: &[std::path::PathBuf], name: &ObjectName, size: u64) -> bool {
    let name = name.to_string();
    dirs.iter().any(|dir| {
        std::fs::symlink_metadata(dir.join(&name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == size)
    })
}

/// The jobs' view of the chain `document` with the data of its generations from `from` on, its
/// objects read by `source` under the copies `grants` name.
fn held_chain(
    chain: ChainIdentity,
    document: &MemoryChainDocument,
    from: usize,
    source: &str,
    grants: &[Grant],
) -> Result<HeldChain> {
    let mut head: Vec<JobObject> = Vec::new();
    let mut data: Vec<JobObject> = Vec::new();
    let add = |into: &mut Vec<JobObject>, object: &ChainObject| -> Result<()> {
        let object = job_object(&object.name, object.size, source, grants)?;
        if !into.iter().any(|known| known.name == object.name) {
            into.push(object);
        }
        Ok(())
    };
    for (at, generation) in document.generations.iter().enumerate().rev() {
        add(&mut head, &generation.owned)?;
        add(&mut head, &generation.zero)?;
        let object = match &generation.data {
            GenerationData::Empty => continue,
            GenerationData::Raw { object } => object,
            GenerationData::Zfile { object, index, .. } => {
                add(&mut head, index)?;
                object
            }
        };
        if at >= from {
            add(&mut data, object)?;
        }
    }
    Ok(HeldChain {
        chain,
        generations: GenerationNames::of_chain(document),
        head,
        from,
        data,
    })
}

/// The end of a fill's thread, however it ends: one that panicked gives its place back and waits
/// to run again, as any that did not finish.
struct Ending<'a, D: Driver + 'static> {
    engine: &'a Engine<D>,
    key: &'a str,
    finished: bool,
    held_for: Option<Duration>,
}

impl<'a, D: Driver + 'static> Ending<'a, D> {
    fn of(engine: &'a Engine<D>, key: &'a str) -> Self {
        Ending {
            engine,
            key,
            finished: false,
            held_for: None,
        }
    }
}

impl<D: Driver + 'static> Drop for Ending<'_, D> {
    fn drop(&mut self) {
        self.engine
            .fill_ended(self.key, self.finished, self.held_for);
    }
}

/// One object of a fill, read under the copy the root grants it.
fn job_object(name: &ObjectName, size: u64, source: &str, grants: &[Grant]) -> Result<JobObject> {
    let blob = name.to_string();
    let grant = grants
        .iter()
        .find(|grant| grant.blob == blob)
        .ok_or_else(|| EngineError::invalid(format!("the root grants no copy of {blob}")))?;
    Ok(JobObject {
        source: source.to_owned(),
        name: *name,
        copy: grant.copy,
        size,
        extents: Vec::new(),
    })
}

#[cfg(test)]
#[path = "hydration.test.rs"]
mod tests;
