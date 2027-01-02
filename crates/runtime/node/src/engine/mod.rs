//! The engine and its primitives: what every part of the node reaches for (the store, the VMM
//! driver, the guest link, the node's identity, the ledgers) and the three primitives that order
//! every change to a sandbox: the per-sandbox lock, the operation journal, and the start guards.

mod accepted;
mod attempts;
mod book;
mod chores;
pub(crate) mod counterparts;
mod fence;
mod guards;
pub(crate) mod haste;
mod identity;
pub(crate) mod journal;
mod kept_chains;
mod lanes;
mod live;
mod locks;
mod moves;
mod origin_reads;
mod revisions;
mod shares;
mod stock;
mod tasks;
pub(crate) mod timing;
mod unrecorded;
mod wake;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_domain::SandboxClass;
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, ExecutionId, OperationId, SandboxId,
};
use agentrun_launch::{
    Addition, AdmitConditions, BackendFit, GateEntry, HostMemoryAdmission, HostObject,
    HostPressure, LaunchLease, LaunchLedger, LaunchPlan, MemoryReading, MemoryReservation,
    MemorySources, NodeFacts, PlanConditions, Planes, PressureThresholds, Refusal, Resolution,
    RestoreGate, RootRealization, RootSources, StartKind as PlanStart, plan,
};
use agentrun_node_store::{
    Begun, NodeState, NodeStore, OperationDraft, PreparedOperation, PreparedRow, RowDraft,
    SandboxEntry, ShardTxn, WriterUse,
};
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{Driver, StockDepth, Vm};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use snafu::ResultExt;

pub use accepted::{AcceptedCreate, HeldStock, PlacedCreate};
pub(crate) use attempts::Patience;
pub use attempts::{AttemptGuard, AttemptJoin, Attempts, Cancels, Entered, Starts};
pub use book::{EngineBook, HostStanding, Intent, RoomStanding, RowTally};
pub use chores::{Chores, Exit};
pub use fence::{AdmissionFence, DrainProgress, FenceReason};
pub use guards::{RestoreGates, RestorePlace, StartGuard};
pub use identity::{NodeIdentity, OWNER_KEY_FILE, load_or_create_owner_key, random_bytes};
pub use journal::{
    ArchiveOwner, ArchivePlan, CHECKPOINT_KIND, CheckpointRecord, DiskVersionsSection, ErrorRecord,
    HandoffRecord, OperationRequest, RootfsSection, SNAPSHOT_KIND, TimingSection, VersionedDisk,
};
pub use lanes::{Lane, LaneError, LaneKind, Lanes};
pub(crate) use live::holds_after_restore;
pub use live::{Launch, Live, LiveVm};
pub use locks::{Access, GateState, HeldBack, RecoveryGate, SandboxGuard, SandboxLocks};
pub use moves::Moves;
pub(crate) use origin_reads::{AdmittedReads, ObjectRead, OriginRead, OriginReads, Untrusted};
pub(crate) use stock::{BuildGuard, Pick};
pub use stock::{StockClaim, StockCount, StockView, WarmStock};
pub use timing::Received;
pub use unrecorded::{UnrecordedKill, UnrecordedKills};

pub use book::scratch_mib_of;
pub(crate) use book::{demand_of, disk_mib_of};
pub(crate) use journal::{
    advance, applied, begin, decode, failed, in_doubt, next_generation, replay, section,
};
pub(crate) use tasks::{Claimed, Step, Tasks, Threads};
pub(crate) use wake::Wake;

use crate::clock::{Clock, SystemClock};
use crate::error::{EngineError, HaltedSnafu, IoSnafu, Result, StoreSnafu, SubsystemSnafu};
use crate::kp;
use crate::metrics::{EvictedLabel, METRICS, ObjectLabel, RowState};
use crate::progress::{Mark, Progress, SETTLING, Stall, stall_of};
use crate::settings::EngineSettings;
use crate::subsystems::{
    ArchiveAuthority, GuestAgent, GuestTarget, MountPlane, NetworkPlane, NoArchives, NoMounts,
    NoNetwork, NoPublication, NoRemote, NoSessions, Publication, RemoteStore, SessionActivity,
    StartAssembly,
};

/// Where the engine stands since its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Inventory runs: every route but health answers `503`.
    Inventory,
    /// Adopted guests are asked whether they are usable; admission stays closed.
    Settling,
    /// Everything is served.
    Serving,
    /// The process stops.
    Stopping,
}

impl Phase {
    /// The phase's text, as health reports it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Phase::Inventory => "inventory",
            Phase::Settling => "settling",
            Phase::Serving => "serving",
            Phase::Stopping => "stopping",
        }
    }
}

/// An agent's probe record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeState {
    /// Probes missed in a row.
    pub misses: u32,
    /// Since when the agent is reported unresponsive, in Unix milliseconds: the first check it
    /// missed.
    pub unresponsive_since_ms: Option<i64>,
    /// The first of the checks missed in a row.
    pub(crate) first_miss_ms: Option<i64>,
    /// When the agent was asked last.
    pub(crate) asked_at: Option<Instant>,
    /// Whether it is asked now.
    pub(crate) asking: bool,
}

/// An own pause that left its VM running, waiting for its retry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnPauseRetry {
    /// The pause's cause.
    pub cause: agentrun_identity::OwnPauseCause,
    /// The moment that makes the pause the one it is.
    pub anchor: i64,
    /// The next attempt's number.
    pub attempt: u32,
    /// When the next attempt is due, in Unix milliseconds.
    pub next_at_ms: i64,
    /// When the attempt before failed, in Unix milliseconds.
    pub failed_at_ms: i64,
}

/// What the engine is built from.
pub struct EngineParts<D: Driver> {
    /// The settings.
    pub settings: EngineSettings,
    /// The node store, opened with an [`EngineBook`] ([`Engine::open_store`]).
    pub store: NodeStore,
    /// The VMM driver.
    pub driver: D,
    /// The node's identity.
    pub identity: NodeIdentity,
    /// The wall clock.
    pub clock: Arc<dyn Clock>,
    /// The link to guest agents.
    pub guest: Arc<dyn GuestAgent>,
    /// The realization of starts.
    pub assembly: Arc<dyn StartAssembly>,
    /// The native network.
    pub network: Arc<dyn NetworkPlane>,
    /// The mount plane.
    pub mounts: Arc<dyn MountPlane>,
    /// Data-plane session activity.
    pub sessions: Arc<dyn SessionActivity>,
    /// Publication and archives.
    pub publication: Arc<dyn Publication>,
    /// Where the node reads objects it does not hold.
    pub remote: Arc<dyn RemoteStore>,
    /// The control store's archive calls.
    pub archives: Arc<dyn ArchiveAuthority>,
    /// The control store's calls for the disk versions that are to be durable.
    pub version_cell: Arc<dyn crate::versions::VersionAuthority>,
    /// Where the objects of those versions go.
    pub version_origin: Arc<dyn crate::versions::VersionOrigin>,
    /// The control store's calls for the lists that a tenant reads of its disk versions.
    pub version_index: Arc<dyn crate::versions::VersionIndex>,
    /// The catalog of the tenants' network policies, where the node keeps one: what a run's
    /// network is judged by after it opened.
    pub policies: Option<crate::policies::PolicyCatalog>,
    /// The marks of what must move while the process is healthy.
    pub progress: Arc<Progress>,
    /// The sampler's first reading of host memory.
    pub memory: MemoryReading,
    /// The disk guard's measurement of the filesystems that hold node data.
    pub disk: Arc<dyn crate::flat::DiskMeter>,
    /// The node's CPU template catalog (`cpu.templates`), read and checked; none derives the
    /// node's one template from its host.
    pub cpu_catalog: Option<CpuTemplateCatalog>,
}

impl<D: Driver> EngineParts<D> {
    /// The parts of a node with no native network, mount plane, data plane or publication, on
    /// the host's wall clock, whose host memory is not measured.
    pub fn new(
        settings: EngineSettings,
        store: NodeStore,
        driver: D,
        identity: NodeIdentity,
        guest: Arc<dyn GuestAgent>,
        assembly: Arc<dyn StartAssembly>,
    ) -> Self {
        let origin = crate::subsystems::RemoteChannel::new(settings.run_dir.join("remote.sock"));
        EngineParts {
            settings,
            store,
            driver,
            identity,
            clock: Arc::new(SystemClock),
            guest,
            assembly,
            network: Arc::new(NoNetwork),
            mounts: Arc::new(NoMounts),
            sessions: Arc::new(NoSessions),
            publication: Arc::new(NoPublication),
            remote: Arc::new(NoRemote),
            archives: Arc::new(NoArchives),
            version_cell: Arc::new(crate::versions::NoVersionAuthority),
            version_origin: Arc::new(origin),
            version_index: Arc::new(crate::versions::NoVersionIndex),
            policies: None,
            progress: Arc::new(Progress::new()),
            memory: MemoryReading {
                total_bytes: u64::MAX / 2,
                available_bytes: u64::MAX / 2,
                stall_centipercent: 0,
            },
            disk: Arc::new(crate::flat::Unmeasured),
            cpu_catalog: None,
        }
    }
}

impl<D: Driver> fmt::Debug for EngineParts<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EngineParts")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// The part of a chain of `total` generations above an image of its first `held`: its first
/// and last generation, counted from the chain's base; none where the image holds none or all.
pub(crate) fn part_after(held: usize, total: usize) -> Option<(u32, u32)> {
    if held == 0 || held >= total {
        return None;
    }
    Some((u32::try_from(held).ok()?, u32::try_from(total - 1).ok()?))
}

/// Whether generations `first` to `last` of `document` hold a page of data: a part device presents
/// those pages, and one of generations that own nothing, or zeros only, would present none. A chain
/// over such a part is restored over the device of the whole chain.
pub(crate) fn holds_data(
    document: &agentrun_artifact_format::MemoryChainDocument,
    (first, last): (u32, u32),
) -> bool {
    (document.generations.iter().zip(0u32..))
        .any(|(generation, at)| (first..=last).contains(&at) && generation.data_pages() > 0)
}

/// The engine's state, shared by every call and thread.
pub(crate) struct Core<D: Driver> {
    pub(crate) settings: EngineSettings,
    pub(crate) store: NodeStore,
    pub(crate) driver: D,
    pub(crate) identity: NodeIdentity,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) guest: Arc<dyn GuestAgent>,
    pub(crate) assembly: Arc<dyn StartAssembly>,
    pub(crate) network: Arc<dyn NetworkPlane>,
    pub(crate) mounts: Arc<dyn MountPlane>,
    pub(crate) sessions: Arc<dyn SessionActivity>,
    pub(crate) publication: Arc<dyn Publication>,
    pub(crate) remote: Arc<dyn RemoteStore>,
    pub(crate) archives: Arc<dyn ArchiveAuthority>,
    pub(crate) version_cell: Arc<dyn crate::versions::VersionAuthority>,
    pub(crate) version_origin: Arc<dyn crate::versions::VersionOrigin>,
    pub(crate) version_index: Arc<dyn crate::versions::VersionIndex>,
    pub(crate) policies: Option<crate::policies::PolicyCatalog>,
    pub(crate) fence: AdmissionFence,
    pub(crate) gate: RecoveryGate,
    pub(crate) locks: SandboxLocks,
    pub(crate) attempts: Arc<Attempts>,
    pub(crate) live: Live<D::Vm>,
    pub(crate) launch_ledger: Mutex<LaunchLedger>,
    pub(crate) host_memory: HostMemoryAdmission,
    pub(crate) pressure: Mutex<HostPressure>,
    /// The size of the host's memory, in bytes.
    pub(crate) host_memory_bytes: std::sync::atomic::AtomicU64,
    /// How busy the host's CPUs are, as the sampler read them last.
    pub(crate) host_cpu: Mutex<Option<crate::host_cpu::HostCpu>>,
    /// The host memory reserved for each placed create the node accepted and did not start yet.
    pub(crate) accepted_memory: Mutex<AHashMap<OperationId, MemoryReservation>>,
    /// Told of everything the node reports that moves.
    pub(crate) moves: Moves,
    pub(crate) revision_floor: revisions::RevisionFloor,
    /// The disk's last reading, in millionths used.
    pub(crate) disk_used_ppm: std::sync::atomic::AtomicU64,
    /// The walk that measures the node's stores: only the disk's measurement takes it.
    pub(crate) store_walk: parking_lot::Mutex<crate::store_sizes::StoreWalk>,
    pub(crate) restore_gate: Arc<RestoreGates>,
    pub(crate) chores: Chores,
    /// The exits that may be deaths, each waiting for its sandbox's lock.
    pub(crate) deaths: Chores,
    /// The SDK daemons the node watches, and the replacements due.
    pub(crate) envd: Arc<crate::envd::EnvdWatches>,
    pub(crate) unrecorded: UnrecordedKills,
    pub(crate) unrecorded_at_start: Mutex<Vec<UnrecordedKill>>,
    /// The deaths whose end the store did not take.
    pub(crate) unrecorded_deaths: Mutex<AHashMap<SandboxId, crate::entry::death::UnrecordedDeath>>,
    /// The running rows that the last sweep found with no VMM, each with the VMM it names.
    pub(crate) without_vmm: Mutex<AHashMap<SandboxId, BackendId>>,
    pub(crate) phase: Mutex<Phase>,
    /// The operations a restart found half done, not finished yet.
    pub(crate) unfinished: Mutex<Vec<crate::recovery::finish::Unfinished>>,
    /// The running sandboxes whose network is owed something.
    pub(crate) network_mends: crate::entry::network_mend::NetworkMends,
    /// The sandboxes whose network their tenant may not use any more.
    pub(crate) revocations: crate::entry::authority::Revocations,
    /// Whether this process's recovery ended, which alone leaves such work.
    pub(crate) recovered: AtomicBool,
    pub(crate) alive: AtomicBool,
    pub(crate) cpu_templates: CpuTemplateSet,
    pub(crate) probes: Mutex<AHashMap<SandboxId, ProbeState>>,
    /// The agents asked now.
    pub(crate) agents_asked: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) own_pauses: Mutex<AHashMap<SandboxId, OwnPauseRetry>>,
    /// The own pauses that are due and those that run.
    pub(crate) own_tasks: crate::entry::own_pauses::OwnTasks,
    /// The trims that guests run before their captures.
    pub(crate) trims: crate::entry::trim::Trims,
    /// When the last whole pass over the unclaimed checkpoints ended.
    pub(crate) orphans_swept: Mutex<Instant>,
    pub(crate) unreserved: Mutex<AHashSet<SandboxId>>,
    /// The memory encodes running, one for each artifact.
    pub(crate) encodes: crate::entry::encode::EncodeFlights,
    /// The owed memory encodes that failed, and when each is tried again.
    pub(crate) encode_tries: Mutex<crate::entry::owed_encodes::Tries>,
    /// Wakes the loop that settles the owed memory encodes: a stop owes one.
    pub(crate) encodes_owed: Wake<()>,
    /// The chains of the memory bases that checkpoints were published over lately.
    pub(crate) memory_bases: crate::entry::memory_bases::MemoryBases,
    pub(crate) unaccounted: Mutex<AHashSet<BackendId>>,
    /// The VMMs that ended while an inventory runs: it owes no one an account of them.
    pub(crate) ended_vmms: Mutex<AHashSet<BackendId>>,
    /// The admissions that are retired and whose record the next commit of their row writes.
    pub(crate) cut_admissions: Mutex<AHashMap<SandboxId, crate::entry::admit::CutAdmission>>,
    /// What must move while the process is healthy.
    pub(crate) progress: Arc<Progress>,
    /// Whether a recovery that waits is to give up: the process stops.
    pub(crate) recovery_stopped: AtomicBool,
    /// When the last lifecycle sweep ended.
    pub(crate) swept: Mutex<Option<Instant>>,
    pub(crate) lanes: Lanes,
    pub(crate) started_ms: i64,
    pub(crate) stock: WarmStock,
    pub(crate) warm_profiles: Mutex<Vec<crate::entry::WarmProfile>>,
    /// Which of their builds wait after a guest that failed.
    pub(crate) refill_waits: Mutex<crate::entry::RefillWaits>,
    /// The retirement of the publication store's objects, where it is due and waits.
    pub(crate) retirement: crate::entry::maintenance::Retirement,
    /// The templates that the cell's last push names; none until one was heard.
    pub(crate) pushed_templates: Mutex<Option<ahash::AHashSet<String>>>,
    /// The templates whose startup build runs.
    pub(crate) startup_builds: Mutex<AHashSet<String>>,
    /// The node file's templates whose registration has not ended: the node serves before it.
    pub(crate) registering: Mutex<AHashSet<String>>,
    pub(crate) jobs: crate::entry::publish::JobTurns,
    /// The archives' loop.
    pub(crate) archive_tasks: crate::entry::archive_tasks::ArchiveTasks,
    /// Whether a thread tells the cell of the archives and handoffs that did not commit.
    pub(crate) telling_failures: AtomicBool,
    /// The replicas' loop.
    pub(crate) replica_tasks: crate::entry::replica_tasks::ReplicaTasks,
    pub(crate) pulls: crate::entry::pull::Pulls,
    pub(crate) marks: crate::entry::admit::Marks,
    /// The diagnostics store and the offers its writer confirmed; none where it did not open.
    pub(crate) diagnostics: crate::entry::diagnostics::Recorder,
    /// The VMs held paused at a running handoff's stop, the room held for inbound moves, and
    /// the replica rounds.
    pub(crate) mobility: crate::entry::handoff::Mobility<D::Vm>,
    /// The sandboxes whose captures wait for nothing more.
    pub(crate) haste: haste::Haste,
    /// The guests that are told that they run on after a capture.
    pub(crate) counterparts: Arc<counterparts::Counterparts>,
    /// The flat memory catalog.
    pub(crate) flat: Arc<crate::flat::FlatCatalog>,
    /// The memory chains of the checkpoints restored here lately.
    pub(crate) checkpoint_chains: crate::flat::CheckpointChains,
    /// The chains the flat memory build wants.
    pub(crate) flat_builds: crate::flat::Builds,
    /// The memory chains' documents read last.
    kept_chains: kept_chains::KeptChains,
    /// The pushed startup checkpoints laid out here, and the fills of their jobs.
    pub(crate) hydration: crate::entry::hydration::Hydration,
    /// Holds the lines of slow starts to a few a second.
    pub(crate) slow_starts: agentrun_telemetry::LogRate,
    /// The settling of served disks: the closures' locks and what was laid out.
    pub(crate) disk_settling: crate::entry::disk_settle::DiskSettling,
    /// The manifests the node holds, and where telling the remote process them stands.
    pub(crate) held: crate::entry::held::HeldLedger,
    /// The filled parts a restore lays over a flat memory image of a prefix of its chain.
    pub(crate) parts: Arc<crate::flat::PartStore>,
    /// The layers the rounds of inbound running handoffs fill.
    pub(crate) round_parts: crate::entry::round_part::RoundParts,
    /// The disks that the rounds of inbound handoffs fill.
    pub(crate) round_disks: crate::entry::round_disk::RoundDisks,
    /// The disk guard's measurement.
    pub(crate) disk: Arc<dyn crate::flat::DiskMeter>,
    /// The last reading of each data directory: where new work is placed.
    pub(crate) disk_readings: Arc<crate::flat::DiskReadings>,
    /// The delta roots of the data directories.
    pub(crate) shards: agentrun_chains::Shards,
    /// The bytes that the maintenance jobs and the pauses hold, and the room they are admitted by.
    pub(crate) ledger: crate::ledger::MaintenanceLedger,
    /// The shards the templates being decoded are homed in.
    pub(crate) homes: crate::entry::home::TemplateHomes,
    /// Wakes the lifecycle sweep before its period.
    pub(crate) sweeps: Wake<()>,
    /// Wakes the loop that decodes memory images and lays disks out: a fill ended, or a push asks
    /// for an image.
    pub(crate) flats: Wake<()>,
    /// What the node reads from its origin now, and what it may read there no more.
    pub(crate) reads: Arc<crate::engine::OriginReads>,
    /// One condemnation is held or let go at a time.
    pub(crate) condemning: Mutex<()>,
    /// The condemnations the node database holds.
    pub(crate) condemnations: std::sync::atomic::AtomicU64,
    /// The open stores of disk versions, one object for each directory.
    pub(crate) stores: crate::versions::Stores,
    /// The disk versions that came from elsewhere.
    pub(crate) imports: crate::versions::Imports,
    /// The stores that wait for a compaction.
    pub(crate) compactions: crate::versions::CompactQueue,
    /// The guests that a cut of two disks may have left stopped.
    pub(crate) stopped_guests: crate::entry::StoppedGuests,
    /// The stores whose versions wait for the origin.
    pub(crate) uploads: crate::versions::Lanes,
    /// What each running sandbox holds of the node's disks.
    pub(crate) host_bytes: Mutex<crate::entry::host_bytes::HostBytes>,
    /// What the cell was told of the disk versions here, and what it is told next.
    pub(crate) reports: Arc<crate::versions::Reports>,
    /// When this process began, by the engine's clock: a commit of a version that the process
    /// before it sent is good for a while yet.
    pub(crate) began_ms: i64,
    /// The takes of disk versions that run: one of a sandbox at a time.
    pub(crate) take_turns: crate::entry::disk_versions::TakeTurns,
    /// Whether a sweep of this process opened every store of disk versions once.
    pub(crate) versions_swept: AtomicBool,
}

/// The control process's engine. Cloning it shares it.
pub struct Engine<D: Driver> {
    pub(crate) core: Arc<Core<D>>,
}

impl<D: Driver> Clone for Engine<D> {
    fn clone(&self) -> Self {
        Engine {
            core: Arc::clone(&self.core),
        }
    }
}

impl<D: Driver> fmt::Debug for Engine<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("phase", &*self.core.phase.lock())
            .field("fence", &self.core.fence.reasons())
            .finish_non_exhaustive()
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Opens the node store with the engine's book over `settings`' ceiling. An ended row stays
    /// as long as `settings` say.
    pub fn open_store(
        config: agentrun_node_store::StoreConfig,
        identity: agentrun_node_store::StoreIdentity,
        settings: &EngineSettings,
    ) -> Result<NodeStore> {
        let config = agentrun_node_store::StoreConfig {
            terminal_retention: settings.terminal_retention,
            ..config
        };
        NodeStore::open(
            config,
            identity,
            Box::new(EngineBook::new(settings.ceiling, settings.charge_policy)),
        )
        .context(StoreSnafu)
    }

    /// Builds the engine over its parts. Nothing is recovered yet: the engine is in the
    /// inventory phase, its fence closed (`recovering`), until [`Engine::recover`] ran.
    pub fn new(parts: EngineParts<D>) -> Result<Self> {
        let EngineParts {
            settings,
            store,
            driver,
            identity,
            clock,
            guest,
            assembly,
            network,
            mounts,
            sessions,
            publication,
            remote,
            archives,
            version_cell,
            version_origin,
            version_index,
            policies,
            progress,
            memory,
            disk,
            cpu_catalog,
        } = parts;
        if store.ledger().with_book(|_: &mut EngineBook| ()).is_none() {
            return Err(EngineError::invalid(
                "the node store was not opened with the engine's book",
            ));
        }
        // The driver qualifies the catalog once, here: one it refuses fails the start. Nothing
        // asks it again, as a second answer could move the node off the template its VMs run.
        let cpu_templates = driver
            .cpu_templates(cpu_catalog.as_ref())
            .map_err(|source| {
                crate::error::DriverSnafu {
                    operation: "name its CPU templates",
                }
                .into_error(source)
            })?;
        let began_ms = clock.now_ms();
        let kills_dir = settings.unrecorded_kills_dir();
        let (unrecorded, entries) = UnrecordedKills::open(&kills_dir).context(IoSnafu {
            what: "open the unrecorded kills",
            path: kills_dir.clone(),
        })?;
        let facts = NodeFacts {
            epoch: identity.process_epoch(),
            max_sandboxes: settings.max_sandboxes,
            max_network_slots: settings.max_network_slots,
            mounts_per_sandbox: 0,
            planes: Planes::default(),
            profile: settings.launch_profile,
            mapping_bound_mib: settings.mapping_bound_mib,
        };
        let host_memory = HostMemoryAdmission::new(settings.host_memory, &memory)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let thresholds = PressureThresholds {
            memory_elevated_used_ppm: settings.memory_pressure.elevated_used_ppm,
            memory_elevated_stall_centipercent: settings
                .memory_pressure
                .elevated_stall_centipercent,
            memory_high_used_ppm: settings.memory_pressure.high_used_ppm,
            memory_min_available_mib: settings.host_memory.min_available_mib,
            disk_evict_above_ppm: settings.disk_watermarks.evict_above_ppm,
            disk_high_above_ppm: settings.disk_pressure_ppm.0,
            disk_refuse_above_ppm: settings.disk_pressure_ppm.1,
        };
        let mut pressure = HostPressure::new(thresholds)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        pressure.observe_memory(&memory);
        let restore_gate = RestoreGate::new(settings.max_concurrent_restores)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        METRICS
            .restores_limit
            .set(i64::try_from(settings.max_concurrent_restores).unwrap_or(i64::MAX));
        let (drain, condemnations) = store
            .node()
            .read(|view| Ok((view.operator_drain()?, view.condemnations()?)))
            .context(StoreSnafu)?;
        crate::entry::toolkits::sweep_unfinished(&settings.toolkits_dir());
        crate::entry::toolkits::doubt_after_boot(&settings.toolkits_dir());
        let reads = Arc::new(crate::engine::OriginReads::default());
        reads.distrust(crate::entry::condemn::untrusted_of(&condemnations));
        let remote = Arc::new(crate::engine::AdmittedReads {
            inner: remote,
            reads: Arc::clone(&reads),
        });
        let fence = AdmissionFence::new();
        fence.close(FenceReason::Recovering);
        if drain.is_some() {
            fence.close(FenceReason::Drain);
        }
        let gate = RecoveryGate::new();
        gate.begin_inventory();
        for entry in &entries {
            gate.kill_unrecorded(entry.sandbox_id);
        }
        let started_ms = clock.now_ms();
        let moves = Moves::default();
        let (first_revision, revision_floor) = revisions::RevisionFloor::open(&store, started_ms)?;
        store
            .ledger()
            .with_book(|book: &mut EngineBook| book.count_from(first_revision, moves.clone()));
        let lanes = Lanes::new(settings.lanes);
        let shards = agentrun_chains::Shards::open(&settings.shard_dirs()).context(
            crate::error::ChainSnafu {
                what: "open the data directories' delta roots",
            },
        )?;
        let disk_readings = Arc::new(crate::flat::DiskReadings::new(
            Arc::clone(&disk),
            &settings.shard_dirs(),
        ));
        assembly.judge_room_by(crate::flat::DiskRoom::new(
            Arc::clone(&disk_readings) as _,
            settings.disk_pressure_ppm.1,
        ));
        // Each shard keeps the flat images of its own snapshots.
        let flat = crate::flat::FlatCatalog::open(&settings.shard_dirs())?;
        let parts = crate::flat::PartStore::open(&settings.shard_dirs())?;
        assembly.take_parts_from(Arc::clone(&parts));
        let replica_tasks = crate::entry::replica_tasks::ReplicaTasks::of(&store)?;
        let envd = Arc::new(crate::envd::EnvdWatches::new());
        // What waits for the owner's word on a closed SDK route is due when it comes.
        let drained = Arc::downgrade(&envd);
        sessions.on_sdk_drained(Box::new(move |sandbox, epoch| {
            if let Some(envd) = drained.upgrade() {
                envd.drained(sandbox, epoch);
            }
        }));
        let core = Core {
            flat,
            checkpoint_chains: crate::flat::CheckpointChains::default(),
            flat_builds: crate::flat::Builds::default(),
            kept_chains: kept_chains::KeptChains::default(),
            hydration: crate::entry::hydration::Hydration::default(),
            slow_starts: agentrun_telemetry::LogRate::new(timing::SLOW_START_GAP),
            disk_settling: crate::entry::disk_settle::DiskSettling::default(),
            held: crate::entry::held::HeldLedger::new(u64::try_from(started_ms).unwrap_or(1)),
            parts,
            round_parts: crate::entry::round_part::RoundParts::default(),
            round_disks: crate::entry::round_disk::RoundDisks::default(),
            ledger: crate::ledger::MaintenanceLedger::new(
                Arc::clone(&disk),
                settings.disk_watermarks,
                settings.disk_pressure_ppm.1,
            ),
            disk,
            disk_readings,
            shards,
            homes: crate::entry::home::TemplateHomes::new(settings.sweep_interval),
            sweeps: Wake::new(),
            flats: Wake::new(),
            launch_ledger: Mutex::new(LaunchLedger::new(facts)),
            host_memory,
            pressure: Mutex::new(pressure),
            host_memory_bytes: std::sync::atomic::AtomicU64::new(memory.total_bytes),
            host_cpu: Mutex::new(None),
            accepted_memory: Mutex::new(AHashMap::new()),
            revision_floor,
            disk_used_ppm: std::sync::atomic::AtomicU64::new(0),
            store_walk: parking_lot::Mutex::new(crate::store_sizes::StoreWalk::new(
                crate::store_sizes::stores_of(&settings),
            )),
            restore_gate: Arc::new(RestoreGates::new(restore_gate)),
            chores: Chores::new(),
            deaths: Chores::new(),
            envd,
            unrecorded,
            unrecorded_at_start: Mutex::new(entries),
            unrecorded_deaths: Mutex::new(AHashMap::new()),
            without_vmm: Mutex::new(AHashMap::new()),
            phase: Mutex::new(Phase::Inventory),
            unfinished: Mutex::new(Vec::new()),
            network_mends: crate::entry::network_mend::NetworkMends::default(),
            revocations: crate::entry::authority::Revocations::default(),
            recovered: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            cpu_templates,
            probes: Mutex::new(AHashMap::new()),
            agents_asked: Arc::default(),
            own_pauses: Mutex::new(AHashMap::new()),
            own_tasks: crate::entry::own_pauses::OwnTasks::default(),
            trims: crate::entry::trim::Trims::default(),
            orphans_swept: Mutex::new(Instant::now()),
            unreserved: Mutex::new(AHashSet::new()),
            encodes: crate::entry::encode::EncodeFlights::default(),
            encode_tries: Mutex::default(),
            encodes_owed: Wake::new(),
            memory_bases: crate::entry::memory_bases::MemoryBases::default(),
            unaccounted: Mutex::new(AHashSet::new()),
            ended_vmms: Mutex::new(AHashSet::new()),
            cut_admissions: Mutex::new(AHashMap::new()),
            progress,
            recovery_stopped: AtomicBool::new(false),
            swept: Mutex::new(None),
            lanes,
            started_ms,
            stock: WarmStock::telling(moves.clone()),
            moves,
            warm_profiles: Mutex::new(Vec::new()),
            refill_waits: Mutex::default(),
            retirement: crate::entry::maintenance::Retirement::default(),
            pushed_templates: Mutex::new(None),
            startup_builds: Mutex::new(AHashSet::new()),
            registering: Mutex::new(AHashSet::new()),
            jobs: crate::entry::publish::JobTurns::new(),
            archive_tasks: crate::entry::archive_tasks::ArchiveTasks::new(),
            telling_failures: AtomicBool::new(false),
            replica_tasks,
            pulls: crate::entry::pull::Pulls::new(),
            marks: crate::entry::admit::Marks::new(
                settings.native_marks.0,
                settings.native_marks.1,
            )?,
            mobility: crate::entry::handoff::Mobility::default(),
            haste: haste::Haste::default(),
            counterparts: Arc::default(),
            diagnostics: crate::entry::diagnostics::Recorder::open(&settings),
            settings,
            store,
            driver,
            identity,
            clock,
            guest,
            assembly,
            network,
            mounts,
            sessions,
            publication,
            remote,
            archives,
            version_cell,
            version_origin,
            version_index,
            policies,
            fence,
            gate,
            locks: SandboxLocks::new(),
            attempts: Arc::new(Attempts::new()),
            live: Live::default(),
            reads,
            condemning: Mutex::new(()),
            condemnations: std::sync::atomic::AtomicU64::new(
                u64::try_from(condemnations.len()).unwrap_or(u64::MAX),
            ),
            stores: crate::versions::Stores::default(),
            imports: crate::versions::Imports::default(),
            compactions: crate::versions::CompactQueue::default(),
            stopped_guests: crate::entry::StoppedGuests::default(),
            uploads: crate::versions::Lanes::default(),
            host_bytes: Mutex::default(),
            reports: Arc::default(),
            began_ms,
            take_turns: crate::entry::disk_versions::TakeTurns::default(),
            versions_swept: AtomicBool::new(false),
        };
        Ok(Engine {
            core: Arc::new(core),
        })
    }

    /// The settings.
    pub fn settings(&self) -> &EngineSettings {
        &self.core.settings
    }

    /// The flat memory catalog.
    pub fn flat_memory(&self) -> &Arc<crate::flat::FlatCatalog> {
        &self.core.flat
    }

    /// The checkpoints whose memory an offered flat image holds whole, and whether an execution
    /// maps it: those restored here lately, the last first, then those the cell pushed here.
    pub fn decoded_checkpoints(&self) -> Vec<(ArtifactId, bool)> {
        let mut mapped: ahash::AHashMap<agentrun_identity::ChainIdentity, bool> =
            ahash::AHashMap::new();
        for image in self.core.flat.view() {
            if let (true, Some(chain)) = (image.offered && image.has_data, image.chain) {
                *mapped.entry(chain).or_default() |= image.leases > 0;
            }
        }
        if mapped.is_empty() {
            return Vec::new();
        }
        let pushed = self.held_startups();
        let pushed = pushed
            .iter()
            .filter_map(|held| Some((held.artifact, held.memory_chain()?)));
        let mut said = ahash::AHashSet::new();
        self.core
            .checkpoint_chains
            .recent()
            .into_iter()
            .chain(pushed)
            .filter(|(artifact, _)| said.insert(*artifact))
            .filter_map(|(artifact, chain)| Some((artifact, *mapped.get(&chain)?)))
            .collect()
    }

    /// One pass of the disk guard: each filesystem above `capacity.disk.evict_above` gives up,
    /// toward `capacity.disk.evict_to`, the hydration store's redundant objects, then unused
    /// scratch bases, then idle flat memory images, then idle filled parts, then the sparse chunk cache's entries no reader
    /// holds, least recently used first, then the store's other objects that nothing keeps,
    /// then the disks settles laid out of served closures, those a distribution asked last, then
    /// landed publications, then the decoded images and the templates that nothing wants.
    /// The lifecycle sweep runs it.
    pub fn guard_disk(&self) -> crate::flat::DiskGuardReport {
        let core = &self.core;
        // Redundant hydrated objects go first, other hydrated objects after the flat images.
        let redundant = self.guard_hydration(crate::hydrated::Standing::Redundant);
        let scratch = self.guard_scratch_bases();
        let mut report = if core.flat.reconciled() {
            crate::flat::guard(
                &core.flat,
                &core.parts,
                core.disk.as_ref(),
                core.settings.disk_watermarks,
            )
        } else {
            crate::flat::DiskGuardReport::default()
        };
        (report.sparse_evicted, report.sparse_evicted_bytes) = self.guard_sparse();
        let ordinary = self.guard_hydration(crate::hydrated::Standing::Ordinary);
        report.hydrated_evicted = redundant.objects + ordinary.objects;
        report.hydrated_evicted_bytes = redundant.bytes.saturating_add(ordinary.bytes);
        let laid = self.guard_laid_disks();
        report.laid_evicted = laid.closures;
        report.laid_evicted_bytes = laid.bytes;
        (report.landed_evicted, report.landed_evicted_bytes) = self.guard_landed();
        (report.scratch_evicted, report.scratch_evicted_bytes) = scratch;
        let images = self.guard_images();
        report.images_evicted = images.images;
        report.images_evicted_bytes = images.bytes;
        report.templates_evicted = images.templates;
        for (kind, bytes) in [
            (EvictedLabel::FlatMemory, report.evicted_bytes),
            (EvictedLabel::MemoryParts, report.parts_evicted_bytes),
            (EvictedLabel::SparseChunks, report.sparse_evicted_bytes),
            (EvictedLabel::Hydrated, report.hydrated_evicted_bytes),
            (EvictedLabel::LaidDisks, report.laid_evicted_bytes),
            (EvictedLabel::Published, report.landed_evicted_bytes),
            (EvictedLabel::ScratchBases, report.scratch_evicted_bytes),
            (EvictedLabel::Images, report.images_evicted_bytes),
        ] {
            METRICS.disk_evicted_bytes_total.with(kind).add(bytes);
        }
        report
    }

    /// One turn of the disk's measurement: sets the pressure, wakes the sweep where it rose, since
    /// only the sweep frees anything, sums the shards' snapshots that are due and goes on with the
    /// walk round the node's stores.
    pub(crate) fn measure_disk(&self) {
        let core = &self.core;
        let change = self.observe_disk_pressure();
        if change.is_some_and(|change| change.after > change.before) {
            core.sweeps.nudge();
        }
        core.homes.measure(&core.settings.shard_dirs());
        core.store_walk.lock().turn(
            std::time::Instant::now(),
            crate::store_sizes::ENTRIES_PER_TURN,
            crate::store_sizes::show,
        );
    }

    /// Reads the disk, keeps each data directory's reading for what is placed until the next, and
    /// sets the pressure: the data directories'
    /// filesystems summed (each counted once), and the system directory's filesystem alone where
    /// it is none of theirs; the reading is the fuller of the two. Nothing measured keeps the
    /// level; a change of level is answered and logged.
    pub fn observe_disk_pressure(&self) -> Option<agentrun_launch::LevelChange> {
        use std::os::unix::fs::MetadataExt;
        let core = &self.core;
        core.disk_readings.refresh();
        let settings = &core.settings;
        let dirs = if settings.data_dirs.is_empty() {
            std::slice::from_ref(&settings.data_dir)
        } else {
            settings.data_dirs.as_slice()
        };
        let mut devices = Vec::with_capacity(dirs.len());
        if let Some(free) = (dirs.iter())
            .filter_map(|dir| core.disk.free_inodes(dir))
            .min()
        {
            (crate::metrics::METRICS.data_dir_free_inodes)
                .set(i64::try_from(free).unwrap_or(i64::MAX));
        }
        let (mut size, mut available, mut measured) = (0u64, 0u64, false);
        for dir in dirs {
            let device = std::fs::metadata(dir).ok().map(|metadata| metadata.dev());
            if device.is_some_and(|device| devices.contains(&device)) {
                continue;
            }
            if let Some(reading) = core.disk.measure(dir) {
                size = size.saturating_add(reading.size);
                available = available.saturating_add(reading.available);
                measured = true;
                devices.extend(device);
            }
        }
        let data = measured.then(|| crate::flat::DiskReading { size, available }.used_ppm());
        let system_device = std::fs::metadata(&settings.system_dir)
            .ok()
            .map(|metadata| metadata.dev());
        let system = if system_device.is_some_and(|device| devices.contains(&device)) {
            None
        } else {
            core.disk
                .measure(&settings.system_dir)
                .map(|reading| reading.used_ppm())
        };
        let used = data.max(system)?;
        core.disk_used_ppm
            .store(used, std::sync::atomic::Ordering::Relaxed);
        let change = core.pressure.lock().observe_disk(used);
        let metrics = &crate::metrics::METRICS;
        metrics
            .disk_used_ppm
            .set(i64::try_from(used).unwrap_or(i64::MAX));
        metrics.disk_pressure.set(match change.after {
            agentrun_launch::PressureLevel::Normal => 0,
            agentrun_launch::PressureLevel::Elevated => 1,
            agentrun_launch::PressureLevel::High => 2,
            agentrun_launch::PressureLevel::Critical => 3,
        });
        if change.before != change.after {
            tracing::warn!(
                used_ppm = used,
                from = agentrun_launch::level_text(change.before),
                to = agentrun_launch::level_text(change.after),
                "the node's disk pressure changes"
            );
            core.moves.note();
        }
        Some(change)
    }

    /// The node store.
    pub fn store(&self) -> &NodeStore {
        &self.core.store
    }

    /// The VMM driver.
    pub fn driver(&self) -> &D {
        &self.core.driver
    }

    /// The name of the link the node gives its guests; none on a node with no native network.
    pub fn guest_link(&self) -> Option<String> {
        self.core.network.native_guest()?.nic.link_key()
    }

    /// The restore format the node writes and reads now, with the link its guests hold.
    pub fn restore_format(&self) -> agentrun_internal_api::models::RestoreFormat {
        agentrun_internal_api::models::RestoreFormat {
            guest_link: self.guest_link(),
            ..crate::entry::restore_format_of(&self.core.driver.restore_format_key())
        }
    }

    /// The CPU templates the node runs under: the one a create pins and every one it qualified.
    pub fn cpu_templates(&self) -> &CpuTemplateSet {
        &self.core.cpu_templates
    }

    /// The node's identity.
    pub fn identity(&self) -> &NodeIdentity {
        &self.core.identity
    }

    /// The admission fence.
    pub fn fence(&self) -> &AdmissionFence {
        &self.core.fence
    }

    /// The recovery gate.
    pub fn gate(&self) -> &RecoveryGate {
        &self.core.gate
    }

    /// The lanes every call runs in.
    pub fn lanes(&self) -> &Lanes {
        &self.core.lanes
    }

    /// The warm index.
    pub fn warm_index(&self) -> &WarmStock {
        &self.core.stock
    }

    /// The phase.
    pub fn phase(&self) -> Phase {
        *self.core.phase.lock()
    }

    /// Whether the node's traffic is degraded: its mark epoch is retiring, so no admission
    /// opens until the next begins, or the next has not yet admitted every running guest again;
    /// or its network process has not served for its grace.
    pub fn traffic_degraded(&self) -> bool {
        self.core.marks.degraded() || self.core.sessions.unserved()
    }

    /// States in the engine's gauges what the node holds now: its rows by state, its warm
    /// stock, the restores that wait, its network process, its condemnations, what its launches
    /// hold of the host and the killed VMMs that have not exited. It reads what
    /// the engine keeps in memory and no database. A scrape calls it before it renders, the
    /// warm tick each second for the metrics file, and the stop before the exit snapshot.
    pub fn note_state(&self) {
        let gauge = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
        let counts = self.core.store.state_counts();
        for state in NodeState::ALL {
            if let Some(label) = RowState::of(*state) {
                let count = counts.get(state).copied().unwrap_or_default();
                METRICS.sandboxes.with(label).set(gauge(count));
            }
        }
        METRICS.restores_waiting.set(gauge(self.restores_waiting()));
        METRICS.net_up.set(i64::from(self.core.sessions.up()));
        METRICS
            .net_traffic_degraded
            .set(i64::from(self.traffic_degraded()));
        METRICS.condemnations_held.set(
            i64::try_from(self.core.condemnations.load(Ordering::Relaxed)).unwrap_or(i64::MAX),
        );
        let (waiting, oldest) = self.core.live.outliving();
        METRICS.launch_release_waiting.set(gauge(waiting));
        METRICS
            .launch_release_oldest_wait_seconds
            .set_duration(oldest);
        let committed = self.core.launch_ledger.lock().committed();
        for object in HostObject::ALL {
            METRICS
                .launch_committed
                .with(ObjectLabel(object))
                .set(i64::try_from(committed.get(object)).unwrap_or(i64::MAX));
        }
        let bytes = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
        let memory = &self.core.host_memory;
        (METRICS.host_memory_available_bytes).set(bytes(memory.available_bytes()));
        (METRICS.host_memory_reserved_bytes).set(bytes(memory.reserved_bytes()));
        if let Some(cpu) = self.host_cpu() {
            let busy = u64::from(cpu.busy_ppm) * u64::from(cpu.cpus) / 1_000;
            METRICS.host_cpus.set(i64::from(cpu.cpus));
            METRICS.host_cpus_busy.set(bytes(busy));
        }
        self.note_warm_stock();
    }

    /// The ledger's totals.
    pub fn ledger_view(&self) -> agentrun_launch::LedgerView {
        self.core.with_book(|book| book.view())
    }

    /// Runs `f` on the engine's book, under the ledger's lock.
    pub fn with_book<R>(&self, f: impl FnOnce(&mut EngineBook) -> R) -> R {
        self.core.with_book(f)
    }

    /// Whether the node starts sandboxes over the remote process's devices now: a served root
    /// and device memory are offered only while it serves and the host has room for devices. The
    /// answer may ask the remote process, so it blocks for at most that exchange.
    pub fn offers_remote(&self) -> bool {
        self.core.assembly.offers_remote()
    }

    /// Whether a restore reads its memory through the remote process now: from a device of its, or
    /// by a pager where it presents none. As [`Engine::offers_remote`], it may block.
    pub fn offers_remote_memory(&self) -> bool {
        self.offers_remote() || self.core.assembly.pages_memory()
    }

    /// The launches the launch ledger holds.
    pub fn launches_admitted(&self) -> usize {
        self.core.launch_ledger.lock().len()
    }

    /// The VMMs whose launches are held: they have not been seen to exit.
    pub fn launches_held(&self) -> Vec<(BackendId, SandboxId)> {
        self.core.live.launches()
    }

    /// The sandboxes whose VM handles the node holds.
    pub fn live_vms(&self) -> Vec<(SandboxId, BackendId, ExecutionGeneration)> {
        self.core.live.sandboxes()
    }

    /// Takes the place of a restore in the restore gate, for a caller that asks before the restore
    /// waits for its lane, holds it until the restore ends and says so
    /// (`StartOptions::place_held`). Refused at once past the bound, as capacity: another node may
    /// have room.
    pub fn hold_restore(&self) -> Result<RestorePlace> {
        RestorePlace::enter(&self.core.restore_gate, GateEntry::Restore)
            .map_err(EngineError::refused)
    }

    /// [`Engine::hold_restore`] for a take that waits for its guest.
    pub fn hold_take(&self) -> Result<RestorePlace> {
        RestorePlace::enter(&self.core.restore_gate, GateEntry::Take).map_err(EngineError::refused)
    }

    /// [`Engine::hold_restore`] for a fork's child, which its coordinator named this node for: it
    /// waits for its place until `deadline`, on no thread.
    pub async fn hold_child(&self, deadline: Instant) -> Result<RestorePlace> {
        RestorePlace::child(&self.core.restore_gate, deadline)
            .await
            .map_err(EngineError::refused)
    }

    /// The restores the restore gate holds.
    pub fn restores_held(&self) -> u64 {
        self.core.restore_gate.held()
    }

    /// The fork children waiting at the restore gate for a place.
    pub fn restores_waiting(&self) -> usize {
        self.core.restore_gate.waiting()
    }

    /// The probe record of a sandbox's agent.
    pub fn probe_state(&self, sandbox: &SandboxId) -> ProbeState {
        self.core
            .probes
            .lock()
            .get(sandbox)
            .copied()
            .unwrap_or_default()
    }

    /// The own pause of a sandbox waiting for its retry.
    pub fn own_pause_retry(&self, sandbox: &SandboxId) -> Option<OwnPauseRetry> {
        self.core.own_pauses.lock().get(sandbox).copied()
    }

    /// Records a reading of host memory: host memory admission reserves from it, and host
    /// pressure follows it.
    pub fn record_memory(&self, reading: &MemoryReading) {
        let core = &self.core;
        core.host_memory.record_reading(reading);
        core.host_memory_bytes
            .store(reading.total_bytes, Ordering::Relaxed);
        let moved = {
            let mut pressure = core.pressure.lock();
            let before = (pressure.level(), pressure.memory_step());
            pressure.observe_memory(reading);
            before != (pressure.level(), pressure.memory_step())
        };
        if moved {
            core.moves.note();
        }
    }

    /// Records how busy the host's CPUs are. The node states it at its next beat; nothing is
    /// admitted or refused by it.
    pub fn record_cpu(&self, reading: crate::host_cpu::HostCpu) {
        *self.core.host_cpu.lock() = Some(reading);
    }

    /// How busy the host's CPUs are; none before the sampler's second reading.
    pub fn host_cpu(&self) -> Option<crate::host_cpu::HostCpu> {
        *self.core.host_cpu.lock()
    }

    /// How deep the stocks are that the node keeps for its next starts: its VMM processes and its
    /// network slots. One that it does not keep is none.
    pub fn start_stocks(&self) -> (Option<StockDepth>, Option<StockDepth>) {
        let slots = self.core.network.network_state().map(|state| StockDepth {
            ready: state.stock.ready.min(state.stock.target),
            wanted: state.stock.target,
        });
        let kept = |depth: &StockDepth| depth.wanted > 0;
        (
            self.core.driver.process_stock().filter(kept),
            slots.filter(kept),
        )
    }

    /// The pressure level the node reports.
    pub fn pressure(&self) -> agentrun_launch::PressureLevel {
        let full = self.core.with_book(|book| book.view().is_full());
        self.core.pressure.lock().reported_level(full)
    }

    /// The signal of everything the node reports that moves.
    pub fn moves(&self) -> &Moves {
        &self.core.moves
    }

    /// The room of the node and what it states of its host, at one capacity revision. The node
    /// takes no placement while the operator's drain holds, or where its placement `stopped`.
    pub fn node_standing(&self, stopped: bool) -> (HostStanding, RoomStanding) {
        let core = &self.core;
        let total_mib = core.host_memory_bytes.load(Ordering::Relaxed) >> 20;
        let full = core.with_book(|book| book.view().is_full());
        let (pressure, used_mib) = {
            let pressure = core.pressure.lock();
            (
                pressure.reported_level(full),
                pressure.reported_used_mib(total_mib),
            )
        };
        let host = HostStanding {
            pressure,
            memory: used_mib
                .filter(|_| total_mib > 0)
                .map(|used_mib| (total_mib, used_mib)),
            draining: stopped || core.fence.has(FenceReason::Drain),
            traffic_degraded: self.traffic_degraded(),
        };
        (host, core.with_book(|book| book.standing(host)))
    }

    /// The capacity revision every standing read from now on carries, or a higher one.
    pub fn capacity_revision(&self) -> u64 {
        self.core.with_book(|book| book.revision())
    }

    /// Keeps the number the next process counts its revisions from ahead of those in use.
    pub(crate) fn keep_revisions_ahead(&self) {
        let core = &self.core;
        if let Err(error) = core
            .revision_floor
            .keep_ahead(&core.store, self.capacity_revision())
        {
            tracing::warn!(%error, "the revisions' floor was not written");
        }
    }

    /// Holds the operator drain: stored before the answer.
    pub fn hold_drain(&self, reason: &str) -> Result<()> {
        self.core
            .store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.set_operator_drain(Some(reason))
            })
            .context(StoreSnafu)?;
        self.core.fence.close(FenceReason::Drain);
        self.core.moves.note();
        Ok(())
    }

    /// Ends the operator drain.
    pub fn end_drain(&self) -> Result<()> {
        self.core
            .store
            .node()
            .write(WriterUse::Metadata, |txn| txn.set_operator_drain(None))
            .context(StoreSnafu)?;
        self.core.fence.clear(FenceReason::Drain);
        self.core.moves.note();
        Ok(())
    }

    /// The operator drain's progress: it reads the ledger, then the live rows.
    pub fn drain_progress(&self) -> DrainProgress {
        if !self.core.fence.has(FenceReason::Drain) {
            return DrainProgress::Open;
        }
        let view = self.ledger_view();
        if view.in_flight > 0
            || view.offers > 0
            || view.accepts > 0
            || self.core.attempts.count() > 0
        {
            return DrainProgress::Draining;
        }
        let lives = self
            .core
            .store
            .live_rows()
            .iter()
            .any(|row| row.state != NodeState::Warm);
        if lives {
            DrainProgress::Draining
        } else {
            DrainProgress::Empty
        }
    }

    /// Whether a checkpoint is left on the node; one is taken to be where the store does not say.
    pub fn keeps_checkpoints(&self) -> bool {
        let rows = self.core.store.node().read(|view| view.artifacts());
        rows.map_or(true, |rows| !rows.is_empty())
    }

    /// Ends the driver's process stock: the node's stop, once the network recorded its slots.
    pub fn end_process_stock(&self) {
        self.core.driver.end_pool();
    }

    /// Names where the driver's jailed partitions take the network slots their processes are
    /// born holding.
    pub fn set_slot_source(&self, source: std::sync::Arc<dyn agentrun_vmm_driver::SlotSource>) {
        self.core.driver.set_slot_source(source);
    }

    /// Stops the engine as a stopping process does: its lanes close, the exit queue stops, and
    /// nothing it holds writes again. Its VMMs run on: a restart adopts them.
    pub fn halt(&self) {
        self.core.alive.store(false, Ordering::SeqCst);
        *self.core.phase.lock() = Phase::Stopping;
        self.core.lanes.close();
        self.core.chores.stop();
        self.core.deaths.stop();
        self.core.envd.stop();
    }

    /// Stops the engine as [`Engine::halt`] does, once it cancels every start in flight, then waits until no call holds a place of a lane or `until` passes: a call still
    /// running when the runtime shuts down would find its timers gone. Its VMMs run on. Answers
    /// the calls still in flight. It blocks: run it off the runtime's workers.
    pub fn halt_and_drain(&self, until: std::time::Instant) -> usize {
        let cancelled = self.core.attempts.close();
        if cancelled > 0 {
            tracing::info!(cancelled, "the stop cancelled the starts in flight");
        }
        self.halt();
        loop {
            let busy = self.core.lanes.busy();
            if busy == 0 || std::time::Instant::now() >= until {
                return busy;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Whether the engine runs.
    pub fn is_alive(&self) -> bool {
        self.core.alive.load(Ordering::SeqCst)
    }

    /// The marks of what must move while the process is healthy.
    pub fn progress(&self) -> &Arc<Progress> {
        &self.core.progress
    }

    /// How long ago the last lifecycle sweep ended.
    pub fn last_sweep(&self) -> Option<std::time::Duration> {
        self.core.swept.lock().map(|ended| ended.elapsed())
    }

    /// Has a recovery that waits for a call to tell something give up, and cancels every start:
    /// the process stops. A restore that is cancelled so leaves its row as it is, and the next
    /// start of the process restores it again.
    pub fn stop_recovery(&self) {
        self.core.recovery_stopped.store(true, Ordering::Release);
        self.core.attempts.close();
    }

    /// What has not moved for `node.progress_stall_secs`: a mark of the process, or the oldest try
    /// that recovers a sandbox or asks its guest. Each such try ends by itself, answered or not,
    /// so the number of silent guests is no stall. None while the process makes progress.
    pub fn stalled(&self) -> Option<Stall> {
        self.stalled_at(Instant::now())
    }

    pub(crate) fn stalled_at(&self, now: Instant) -> Option<Stall> {
        let core = &self.core;
        let tried = core.gate.oldest_try().map(|(sandbox, moved)| Mark {
            name: SETTLING,
            subject: format!("sandbox {sandbox}"),
            moved,
        });
        (tried.into_iter().chain(core.progress.oldest()))
            .min_by_key(|mark| mark.moved)
            .and_then(|mark| stall_of(mark, core.settings.progress_stall, now))
    }
}

impl<D: Driver + 'static> Core<D> {
    /// The checkpoint a memory chain is of, where a restore or a push named it here.
    pub(crate) fn checkpoint_of(
        &self,
        chain: &agentrun_identity::ChainIdentity,
    ) -> Option<ArtifactId> {
        self.checkpoint_chains
            .restored_of(chain)
            .or_else(|| self.hydration.pushed_of(chain))
    }

    /// Admits `what`, which adds bytes to the node's disk: refused `disk_full` while the disk's
    /// pressure is critical.
    pub(crate) fn admit_disk(&self, what: &'static str) -> Result<()> {
        if self.pressure.lock().disk_level() == agentrun_launch::PressureLevel::Critical {
            return Err(EngineError::DiskFull {
                what,
                used_percent: crate::flat::percent(self.disk_used_ppm.load(Ordering::Relaxed)),
                refuse_percent: crate::flat::percent(self.settings.disk_pressure_ppm.1),
                location: snafu::location!(),
            });
        }
        Ok(())
    }

    /// Admits a capture `what` of the run of `sandbox` at `generation`: [`Core::admit_disk`],
    /// then, on a node of several data directories, `root_full` where the run's own has no room
    /// (the summed reading hides one full shard). A start's shard is judged by its placement.
    pub(crate) fn admit_capture_disk(
        &self,
        what: &'static str,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<()> {
        self.admit_disk(what)?;
        if self.shards.len() < 2 {
            return Ok(());
        }
        let dir = self
            .assembly
            .run_data_dir(sandbox, generation)
            .unwrap_or_else(|| self.settings.data_dir.clone());
        match crate::flat::DiskRoom::new(Arc::clone(&self.disk), self.settings.disk_pressure_ppm.1)
            .refusal(what, &dir)
        {
            Some(refusal) => Err(refusal),
            None => Ok(()),
        }
    }

    /// The root holding the hold `name`, else the first.
    pub(crate) fn hold_root(&self, name: &str) -> &agentrun_chains::DeltaRoot {
        self.shards
            .of_hold(name)
            .unwrap_or_else(|| self.shards.first())
    }

    /// The root of the data directory holding `path`, else the first.
    pub(crate) fn root_of_path(&self, path: &std::path::Path) -> &agentrun_chains::DeltaRoot {
        self.shards
            .of_path(path)
            .unwrap_or_else(|| self.shards.first())
    }

    /// The checkpoints' directory of the shard the run of `sandbox` at `generation` is laid out
    /// in: its captures stay on the filesystem of its chains.
    pub(crate) fn snapshots_dir_of(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> std::path::PathBuf {
        self.assembly.run_data_dir(sandbox, generation).map_or_else(
            || self.settings.snapshots_dir(),
            |dir| dir.join("snapshots"),
        )
    }

    /// Every data directory's checkpoints' directory.
    pub(crate) fn snapshots_dirs(&self) -> Vec<std::path::PathBuf> {
        self.shards
            .dirs()
            .map(|(dir, _)| dir.join("snapshots"))
            .collect()
    }

    /// What a cold boot of a sandbox of `class` takes on its line after the layout's words: the
    /// settings' words and the network plane's guest link (none on a node with no native
    /// network; a VM with no NIC names none of it).
    pub(crate) fn boot_line(
        &self,
        class: agentrun_domain::SandboxClass,
    ) -> agentrun_vmm_driver::BootLine {
        let mut line = self.settings.boot_line(class);
        line.network = self.network.native_guest().map(|guest| guest.network);
        line
    }

    /// Now, on the wall clock.
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    /// Refuses every call once the engine halted.
    pub(crate) fn check_alive(&self) -> Result<()> {
        if self.alive.load(Ordering::SeqCst) {
            Ok(())
        } else {
            HaltedSnafu.fail()
        }
    }

    /// Enters the start of another run of `sandbox`, whose lock the caller holds or which nobody
    /// else asks anything of, for at most `budget`. `run` is the one a caller can name. One that a
    /// kill waits for is cancelled.
    pub(crate) fn enter_start(
        &self,
        sandbox: SandboxId,
        run: Option<ExecutionId>,
        budget: Duration,
    ) -> AttemptGuard {
        let attempt = (self.attempts).enter_held(sandbox, run, Instant::now() + budget);
        // Asked after it entered: a kill hurries first and cancels then.
        if self.haste.cuts(&sandbox) {
            attempt.cancel_flag().cancel();
        }
        attempt
    }

    /// Takes the sandbox's lock for `access`.
    pub(crate) fn lock(&self, sandbox: SandboxId, access: Access) -> Result<SandboxGuard> {
        self.check_alive()?;
        let guard = self.locks.acquire(sandbox, access, &self.gate)?;
        self.check_alive()?;
        Ok(guard)
    }

    /// [`Core::lock`] that waits no longer than `until` for another call to let the sandbox go:
    /// none where it did not.
    pub(crate) fn lock_until(
        &self,
        sandbox: SandboxId,
        access: Access,
        until: Instant,
    ) -> Result<Option<SandboxGuard>> {
        self.check_alive()?;
        self.gate.check(&sandbox, access)?;
        let patience = until.saturating_duration_since(Instant::now());
        let Some(guard) = self.locks.acquire_within(sandbox, patience) else {
            return Ok(None);
        };
        self.gate.check(&sandbox, access)?;
        self.check_alive()?;
        Ok(Some(guard))
    }

    /// Files a VM's handle, which an operation held or a start made. The exit of a VMM that ended
    /// meanwhile found no handle filed, so whether it was a death is asked from here.
    pub(crate) fn file(&self, sandbox: SandboxId, live: LiveVm<D::Vm>) -> Option<LiveVm<D::Vm>> {
        let (backend_id, generation) = (live.backend_id, live.generation);
        let ended = self.driver.when_ended(&live.vm);
        let before = self.live.file(sandbox, live);
        if let Some(status) = ended.status() {
            self.deaths.push(Exit {
                sandbox,
                backend_id,
                generation,
                status,
                // Its exit may have given its backings back before this.
                backing_ended: self.assembly.backing_ended(sandbox, generation),
            });
        }
        before
    }

    /// The live row of a sandbox.
    pub(crate) fn row(&self, sandbox: &SandboxId) -> Option<Arc<SandboxEntry>> {
        self.store.row(sandbox)
    }

    /// Whether the VMM `backend` shows a display: its driver named the framebuffer in its run
    /// directory before the VM ran.
    pub(crate) fn shows_display(&self, backend: BackendId) -> bool {
        agentrun_vmm_driver::jail::run_dir::RunDir::new(&self.settings.system_dir, backend)
            .framebuffer()
            .exists()
    }

    /// The row of a sandbox, ended rows included.
    pub(crate) fn row_any(&self, sandbox: &SandboxId) -> Result<Option<Arc<SandboxEntry>>> {
        self.store.row_any(sandbox).context(StoreSnafu)
    }

    /// What admission decides on beside the ledger's room.
    pub(crate) fn conditions(&self) -> AdmitConditions {
        AdmitConditions {
            fence_closed: self.fence.is_closed(),
            data_full: false,
        }
    }

    /// Runs `f` on the engine's book under the ledger's lock.
    pub(crate) fn with_book<R>(&self, f: impl FnOnce(&mut EngineBook) -> R) -> R {
        let mut f = Some(f);
        let mut out = None;
        self.store.ledger().with(|book| {
            if let (Some(book), Some(f)) =
                (book.as_any_mut().downcast_mut::<EngineBook>(), f.take())
            {
                out = Some(f(book));
                book.settle();
            }
        });
        match out {
            Some(out) => out,
            None => unreachable_book(),
        }
    }

    /// Runs `f` on the engine's book inside a shard transaction.
    pub(crate) fn book_in<R>(
        txn: &ShardTxn<'_>,
        f: impl FnOnce(&mut EngineBook) -> R,
    ) -> Option<R> {
        let mut f = Some(f);
        txn.ledger(|book| {
            book.as_any_mut()
                .downcast_mut::<EngineBook>()
                .and_then(|book| {
                    let out = f.take().map(|f| f(book));
                    book.settle();
                    out
                })
        })
    }

    /// Commits one step of `sandbox` under its shard's writer: the row (where given) and then
    /// each operation, in one transaction, announcing `intent` to the ledger. The bodies are
    /// encoded before the writer is taken. A failed commit gives back what the intent held.
    pub(crate) fn commit(
        &self,
        operation: &OperationId,
        use_: WriterUse,
        sandbox: SandboxId,
        row: Option<RowDraft>,
        operations: &[OperationDraft],
        intent: Option<Intent>,
    ) -> Result<Option<Arc<SandboxEntry>>> {
        self.check_alive()?;
        let row = row.map(PreparedRow::new).transpose().context(StoreSnafu)?;
        let operations = operations
            .iter()
            .cloned()
            .map(PreparedOperation::new)
            .collect::<std::result::Result<Vec<_>, _>>()
            .context(StoreSnafu)?;
        let ended = row
            .as_ref()
            .is_some_and(|row| row.draft().state == NodeState::Ended);
        // A paused sandbox may have an archive under way, which ends with it.
        let archived = ended
            && self.store.row(&sandbox).is_some_and(|entry| {
                matches!(entry.state, NodeState::Paused | NodeState::Archiving)
            });
        let paused = row
            .as_ref()
            .is_some_and(|row| row.draft().state == NodeState::Paused);
        let cut = self.cut_admissions.lock().get(&sandbox).copied();
        kp::before_commit(operation);
        let written = self.store.shard_for(&sandbox).write(use_, |txn| {
            if let Some(intent) = intent {
                Core::<D>::book_in(txn, |book| book.expect(sandbox, intent));
            }
            let entry = row.map(|row| txn.put_row(row)).transpose()?;
            if ended {
                // No admission opens over an ended run's again: its retired record goes in the
                // write that ends it.
                crate::entry::admit::drop_retired(txn, &sandbox, cut)?;
            } else if let Some(cut) = cut.filter(|_| paused) {
                crate::entry::admit::retire_cut(txn, &sandbox, cut)?;
            }
            for operation in operations {
                txn.put_operation(operation)?;
            }
            Ok(entry)
        });
        match written {
            Ok(entry) => {
                kp::after_commit(operation);
                if cut.is_some() && (ended || paused) {
                    self.cut_admissions.lock().remove(&sandbox);
                }
                if archived {
                    self.archive_tasks.wake.notify(sandbox);
                }
                if ended
                    && entry
                        .as_ref()
                        .is_some_and(|entry| entry.record.replica_period_secs.is_some())
                {
                    self.replica_tasks.tasks.wake.notify(sandbox);
                }
                Ok(entry)
            }
            Err(error) => {
                if intent.is_some() {
                    self.with_book(|book| book.forget(&sandbox));
                }
                Err(error).context(StoreSnafu)
            }
        }
    }

    /// Commits a step that may charge the row more, through the admitted-step path: in the
    /// transaction, under the ledger, the step is admitted for what it adds (a refusal writes
    /// nothing and is answered), then the row and the operations are written.
    #[allow(clippy::type_complexity)]
    pub(crate) fn commit_admitted(
        &self,
        operation: &OperationId,
        use_: WriterUse,
        row: RowDraft,
        operations: &[OperationDraft],
    ) -> Result<std::result::Result<Arc<SandboxEntry>, Refusal>> {
        self.check_alive()?;
        let sandbox = row.sandbox_id;
        let target = self.with_book(|book| book.charge_in(&row.record, row.state.charge()));
        let row = PreparedRow::new(row).context(StoreSnafu)?;
        let operations = operations
            .iter()
            .cloned()
            .map(PreparedOperation::new)
            .collect::<std::result::Result<Vec<_>, _>>()
            .context(StoreSnafu)?;
        let conditions = self.conditions();
        let mut admitted = false;
        kp::before_commit(operation);
        let written = self.store.shard_for(&sandbox).write(use_, |txn| {
            match Core::<D>::book_in(txn, |book| book.admit_step(sandbox, target, conditions)) {
                Some(Ok(agentrun_launch::StepAdmission::Admitted(_))) => admitted = true,
                Some(Ok(agentrun_launch::StepAdmission::NotNeeded)) => {}
                Some(Err(refusal)) => return Ok(Err(refusal)),
                None => {
                    return Ok(Err(Refusal::new(
                        agentrun_launch::RefusalCode::NodeFault,
                        "the node store's book is not the engine's",
                    )));
                }
            }
            let entry = txn.put_row(row)?;
            for operation in operations {
                txn.put_operation(operation)?;
            }
            Ok(Ok(entry))
        });
        match written {
            Ok(Ok(entry)) => {
                kp::after_commit(operation);
                Ok(Ok(entry))
            }
            Ok(Err(refusal)) => Ok(Err(refusal)),
            Err(error) => {
                if admitted {
                    self.with_book(|book| book.forget(&sandbox));
                }
                Err(error).context(StoreSnafu)
            }
        }
    }

    /// Journals a new operation, with the row where given, in one transaction. A replay of the
    /// operation under the same digest answers its record and writes nothing; another digest is
    /// refused `idempotency_conflict`.
    pub(crate) fn journal(
        &self,
        use_: WriterUse,
        operation: &OperationDraft,
        row: Option<RowDraft>,
    ) -> Result<Begun> {
        self.check_alive()?;
        let sandbox = operation.record.sandbox_id;
        let prepared = PreparedOperation::new(operation.clone()).context(StoreSnafu)?;
        let row = row.map(PreparedRow::new).transpose().context(StoreSnafu)?;
        kp::before_commit(&operation.operation_id);
        let begun = self
            .store
            .shard_for(&sandbox)
            .write(use_, |txn| {
                let begun = txn.begin_operation(prepared)?;
                if !begun.is_replay()
                    && let Some(row) = row
                {
                    txn.put_row(row)?;
                }
                Ok(begun)
            })
            .map_err(|error| {
                if error.is_idempotency_conflict() {
                    crate::error::IdempotencyConflictSnafu {
                        operation: operation.operation_id,
                    }
                    .build()
                } else {
                    StoreSnafu.into_error(error)
                }
            })?;
        if !begun.is_replay() {
            kp::after_commit(&operation.operation_id);
        }
        Ok(begun)
    }

    /// The journal entry of an operation of a sandbox.
    pub(crate) fn operation(
        &self,
        sandbox: &SandboxId,
        operation: &OperationId,
    ) -> Result<Option<agentrun_node_store::OperationEntry>> {
        self.store
            .shard_for(sandbox)
            .journal()
            .get(operation)
            .context(StoreSnafu)
    }

    /// The guest target of a run.
    pub(crate) fn target(
        &self,
        entry: &SandboxEntry,
        backend_id: BackendId,
        generation: ExecutionGeneration,
    ) -> Option<GuestTarget> {
        Some(self.run_target(
            entry.sandbox_id,
            entry.record.tenancy,
            entry.record.execution_id?,
            backend_id,
            generation,
        ))
    }

    /// The guest of the run `execution` of `sandbox` at `generation` in the VMM `backend_id`,
    /// before a row names the run.
    pub(crate) fn run_target(
        &self,
        sandbox: SandboxId,
        tenancy: agentrun_identity::Tenancy,
        execution: agentrun_identity::ExecutionId,
        backend_id: BackendId,
        generation: ExecutionGeneration,
    ) -> GuestTarget {
        GuestTarget {
            sandbox_id: sandbox,
            tenancy,
            execution_id: execution,
            generation,
            backend_id,
            vsock: RunDir::new(&self.settings.system_dir, backend_id).vsock_socket(),
            agent_port: self.settings.agent_port(),
            gateway: self.network.gateway(),
        }
    }

    /// Plans a start of `guest_mib` that takes no network slot and admits its top candidate
    /// on the launch ledger.
    pub(crate) fn plan_launch(
        &self,
        start: PlanStart,
        guest_mib: u64,
    ) -> std::result::Result<LaunchLease, Refusal> {
        self.plan_launch_of(start, guest_mib, false)
    }

    /// Plans a start of `guest_mib`, which takes a network slot where `native_network` (a
    /// start with a network binding), and admits its top candidate on the launch ledger.
    pub(crate) fn plan_launch_of(
        &self,
        start: PlanStart,
        guest_mib: u64,
        native_network: bool,
    ) -> std::result::Result<LaunchLease, Refusal> {
        let resolution = Resolution {
            start,
            root: RootSources {
                local: true,
                served: false,
                sealed_chain: start == PlanStart::Restore,
            },
            memory: MemorySources {
                mapped: start == PlanStart::Restore,
                device: false,
                pager: false,
            },
            accepted_roots: vec![RootRealization::Assembled],
            accepted_memory: Vec::new(),
            backend: BackendFit::Qualified,
            native_network,
            mounts: 0,
            guest_memory_mib: guest_mib,
        };
        let mut ledger = self.launch_ledger.lock();
        let launch: LaunchPlan = plan(&resolution, ledger.facts(), PlanConditions::default());
        let candidate = *launch.top()?;
        let lease = ledger.admit(&candidate)?;
        METRICS
            .launch_plans
            .set(i64::try_from(ledger.len()).unwrap_or(i64::MAX));
        Ok(lease)
    }

    /// Releases a launch ledger lease. Idempotent.
    pub(crate) fn release_lease(&self, lease: LaunchLease) {
        let mut ledger = self.launch_ledger.lock();
        ledger.release(lease);
        METRICS
            .launch_plans
            .set(i64::try_from(ledger.len()).unwrap_or(i64::MAX));
    }

    /// Reserves host memory for a start of `guest_mib` of `class`, judged by host pressure.
    pub(crate) fn reserve_memory(
        &self,
        class: SandboxClass,
        guest_mib: u64,
    ) -> std::result::Result<MemoryReservation, Refusal> {
        let level = {
            let pressure = self.pressure.lock();
            pressure.admits(Addition::Start(class))?;
            pressure.level()
        };
        self.host_memory.reserve(class, level, guest_mib)
    }

    /// Records the launch a started VMM holds and arms the watch of its exit.
    pub(crate) fn launched(
        self: &Arc<Self>,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        vm: &D::Vm,
        handover: guards::Handover,
    ) {
        let backend_id = vm.backend_id();
        self.assembly.launched(sandbox, generation, backend_id);
        // Told before the exit's watch is armed, so the network hears of the exit after it.
        self.network.vmm_launched(sandbox, generation.0, backend_id);
        let guards::Handover {
            lease,
            reservation,
            flat,
        } = handover;
        self.live.launched(
            backend_id,
            Launch {
                sandbox,
                lease,
                reservation,
                flat,
                exited: false,
                sealing: false,
            },
        );
        let weak: Weak<Core<D>> = Arc::downgrade(self);
        self.driver.when_ended(vm).on_exit(move |status| {
            if let Some(core) = weak.upgrade()
                && core.alive.load(Ordering::SeqCst)
            {
                core.chores.push(Exit {
                    sandbox,
                    backend_id,
                    generation,
                    status,
                    backing_ended: false,
                });
            }
        });
    }

    /// Records the launch of a VMM adopted at a restart, as [`Core::launched`] does, and takes
    /// back for its run's network a copy of each TAP queue it holds: the stopped process's own
    /// copies closed with it. A queue not taken back costs only its detach at the VMM's exit.
    pub(crate) fn launched_adopted(
        self: &Arc<Self>,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        vm: &D::Vm,
    ) {
        let backend_id = vm.backend_id();
        // A try of the recovery before this one may have.
        if self.live.with_launch(&backend_id, |_| ()).is_some() {
            return;
        }
        self.launched(sandbox, generation, vm, self.adopted(backend_id));
        match self.driver.tap_queues(vm) {
            Ok(queues) if queues.is_empty() => {}
            Ok(queues) => self.network.take_back_queues(sandbox, generation.0, queues),
            Err(error) => tracing::warn!(
                %sandbox,
                %backend_id,
                %error,
                "the TAP queues of an adopted VMM were not taken back; its exit detaches them"
            ),
        }
    }

    /// Releases what an exited VMM held: its launch ledger lease, its host memory reservation,
    /// what its start laid out, and the charge it kept while it exited.
    pub(crate) fn release_exit(&self, exit: &Exit) {
        // Before what it held goes, by which a running inventory knows it.
        self.note_ended(exit.backend_id);
        if let Some(launch) = self.live.exited(&exit.backend_id) {
            self.release_launch(exit.backend_id, launch);
        }
        self.with_book(|book| book.release_exited(exit.backend_id));
        self.live.is_released(&exit.backend_id);
    }

    /// Notes a VMM that ended, where an inventory runs and may have found it before.
    fn note_ended(&self, backend: BackendId) {
        let takes_inventory = *self.phase.lock() == Phase::Inventory;
        if takes_inventory {
            self.ended_vmms.lock().insert(backend);
        }
    }

    /// Gives back what an exited VMM's launch held: its lease, its reservation, its layout.
    fn release_launch(&self, backend_id: BackendId, mut launch: Launch) {
        if let Some(lease) = launch.lease.take() {
            self.release_lease(lease);
        }
        if let Some(reservation) = launch.reservation.take() {
            self.host_memory.give_back(&reservation);
        }
        if let Err(error) = self.assembly.release(launch.sandbox, backend_id) {
            tracing::warn!(
                sandbox = %launch.sandbox,
                %backend_id,
                %error,
                "a launch's layout was not released"
            );
        }
        // The image goes back after the run's link of it: an image no longer offered goes with
        // its last lease.
        drop(launch.flat.take());
    }

    /// What an adopted VMM's launch holds: the lease of the flat memory image its run links,
    /// taken again for the VMM this process did not start.
    pub(crate) fn adopted(&self, backend_id: BackendId) -> guards::Handover {
        guards::Handover {
            flat: self
                .assembly
                .mapped_image(backend_id)
                .map(|id| self.flat.adopt(id)),
            ..guards::Handover::default()
        }
    }

    /// The flat memory image a restore of a checkpoint whose memory chain is `chain` maps with
    /// no device: the offered image of the whole chain, where the node holds one. None leaves
    /// the restore to the checkpoint's own memory.
    #[cfg(test)]
    pub(crate) fn plan_flat(
        &self,
        chain: Option<agentrun_identity::ChainIdentity>,
    ) -> Option<crate::flat::Offer> {
        self.plan_flat_over(chain, false, None)
    }

    /// [`Core::plan_flat`] for a restore of the checkpoint in `directory`: only an image of the
    /// checkpoint's shard, so that the restore ties to one shard.
    pub(crate) fn plan_flat_in(
        &self,
        directory: &std::path::Path,
        chain: Option<agentrun_identity::ChainIdentity>,
    ) -> Option<crate::flat::Offer> {
        self.plan_flat_over(chain, false, Some(directory))
    }

    /// [`Core::plan_flat`] for a restore that may map the chain's newest generations from a
    /// part device (`part_device`): an image of the chain's older generations then serves with
    /// the remote part of the newer ones where the node holds no filled copy of it. Where the
    /// checkpoint's `directory` is named, only an image of its shard is offered.
    pub(crate) fn plan_flat_over(
        &self,
        chain: Option<agentrun_identity::ChainIdentity>,
        part_device: bool,
        directory: Option<&std::path::Path>,
    ) -> Option<crate::flat::Offer> {
        let chain = chain?;
        let root = directory.and_then(|directory| self.flat.root_for(directory));
        let offer = self.chain_document(chain).and_then(|held| {
            self.empty_base(chain, &held.document, root);
            self.flat
                .offers_any()
                .then(|| self.offer_of(chain, &held.document, part_device, root))
                .flatten()
        });
        if offer.is_none() {
            METRICS.flat_memory_misses_total.inc();
        }
        offer
    }

    /// The directories that hold the objects of the node's memory chains: its publication
    /// store's, where an encode writes, the published store a fetch fills, the remote
    /// process's hydration stores, and where the templates that the node file declares lie.
    pub(crate) fn chain_object_dirs(&self) -> Vec<std::path::PathBuf> {
        let artifacts = self
            .settings
            .artifact_root
            .clone()
            .unwrap_or_else(|| self.settings.data_dir.join("artifacts"));
        let mut dirs = vec![
            artifacts.join("published").join("objects"),
            self.settings.data_dir.join("published").join("objects"),
        ];
        for dir in (self.settings.hydration_dirs.iter()).chain(&self.settings.template_dirs) {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs.dedup();
        dirs
    }

    /// The document of chain `chain` the node holds: its canonical text and what it says.
    pub(crate) fn chain_document(
        &self,
        chain: agentrun_identity::ChainIdentity,
    ) -> Option<Arc<kept_chains::ChainDocument>> {
        self.kept_chains.read(&self.chain_object_dirs(), chain)
    }

    /// Installs the empty base of the length of `chain`, whose document is `document`, where the
    /// chain starts with the empty generation of its length and no image holds it yet: the
    /// first such restore of each length makes it, and every chain of that length maps it with
    /// no device under its newer generations.
    fn empty_base(
        &self,
        chain: agentrun_identity::ChainIdentity,
        document: &agentrun_artifact_format::MemoryChainDocument,
        root: Option<&std::path::Path>,
    ) {
        let pages = document.total_pages();
        let Some(first) = document.generations.first() else {
            return;
        };
        if !first.is_empty_of(pages) {
            return;
        }
        let empty = crate::flat::GenerationNames::of(first);
        let offered = match root {
            Some(root) => self.flat.offer_in(std::slice::from_ref(&empty), root),
            None => self.flat.offer(std::slice::from_ref(&empty)),
        };
        if offered.is_some_and(|offer| offer.generations == 1) {
            return;
        }
        let length = pages.saturating_mul(agentrun_artifact_format::PAGE_SIZE);
        // The empty base of the restore's shard, where its checkpoint is named.
        let installed = match root {
            Some(root) => self.flat.install_empty_in(root, chain, empty, length),
            None => self.flat.install_empty(chain, empty, length),
        };
        if let Err(error) = installed {
            tracing::debug!(%chain, %error, "the empty base was not installed");
        }
    }

    /// The offered image of the whole chain `chain`, whose document is `document`.
    fn offer_of(
        &self,
        chain: agentrun_identity::ChainIdentity,
        document: &agentrun_artifact_format::MemoryChainDocument,
        part_device: bool,
        root: Option<&std::path::Path>,
    ) -> Option<crate::flat::Offer> {
        let generations = crate::flat::GenerationNames::of_chain(document);
        let offer = match root {
            Some(root) => self.flat.offer_in(&generations, root),
            None => self.flat.offer(&generations),
        }?;
        if offer.generations == generations.len() {
            return Some(offer);
        }
        // An image of a prefix serves with the filled part of the newer generations laid over
        // it, where the node lays parts and holds that one.
        let (first, last) = part_after(offer.generations, generations.len())?;
        if !self.assembly.lays_parts() {
            return None;
        }
        match self.parts.find(chain, first, last, root) {
            Some(part) => Some(crate::flat::Offer {
                part: Some(part),
                ..offer
            }),
            // The part from its device over the image: the mapped source of the older
            // generations, and the device of the newer ones only.
            None if part_device && holds_data(document, (first, last)) => {
                Some(crate::flat::Offer {
                    remote: Some(crate::flat::RemotePart { chain, first, last }),
                    ..offer
                })
            }
            None => None,
        }
    }

    /// The image of the generations below the remote part the held memory chain of `checkpoint`
    /// lies over, where the part's base is a device: the restore maps the image in the device's
    /// place, and the part's filled copy where the node holds one. None where no image holds
    /// exactly those generations.
    pub(crate) fn plan_under_part(
        &self,
        checkpoint: &std::path::Path,
    ) -> Option<crate::flat::Offer> {
        let part = self.assembly.held_part_over_device(checkpoint)?;
        let held = self.chain_document(part.chain)?;
        let generations = crate::flat::GenerationNames::of_chain(&held.document);
        let below = generations.get(..usize::try_from(part.first).ok()?)?;
        let offer = match self.flat.root_for(checkpoint) {
            Some(root) => self.flat.offer_in(below, root),
            None => self.flat.offer(below),
        }?;
        (offer.generations == below.len()).then(|| crate::flat::Offer {
            part: self
                .parts
                .find(part.chain, part.first, part.last, Some(checkpoint)),
            remote: None,
            under_hold: true,
            ..offer
        })
    }

    /// The remote part of `chain` above a template pushed here, which a restore maps from a part
    /// device over the template's device: the generations from the first a pushed startup
    /// checkpoint's memory chain does not hold to the chain's newest, where that chain is a
    /// proper prefix of `chain` over the same memory. None where the node lays no part.
    pub(crate) fn template_part(
        &self,
        chain: agentrun_identity::ChainIdentity,
    ) -> Option<crate::flat::RemotePart> {
        if !self.assembly.lays_parts() {
            return None;
        }
        let of_chain = self.chain_document(chain)?;
        let generations = crate::flat::GenerationNames::of_chain(&of_chain.document);
        let held = self
            .hydration
            .pushed_chains()
            .into_iter()
            .filter(|pushed| *pushed != chain)
            .filter_map(|pushed| {
                let template = self.chain_document(pushed)?;
                let below = crate::flat::GenerationNames::of_chain(&template.document);
                let is_alike = template.document.regions == of_chain.document.regions;
                (is_alike && generations.starts_with(&below)).then_some(below.len())
            })
            .max()?;
        let (first, last) = part_after(held, generations.len())?;
        Some(crate::flat::RemotePart { chain, first, last })
    }

    /// [`Core::template_part`] where a device can present it.
    pub(crate) fn template_part_device(
        &self,
        chain: agentrun_identity::ChainIdentity,
    ) -> Option<crate::flat::RemotePart> {
        let part = self.template_part(chain)?;
        let held = self.chain_document(chain)?;
        holds_data(&held.document, (part.first, part.last)).then_some(part)
    }

    /// The filled part `part` where a run in the data directory of `beside` can link it: itself, or
    /// where it lies on another filesystem the one copy of it that data directory keeps. A copy
    /// that finds no room is refused, retryable: the start finds its part on another node, or here
    /// once the disk has room.
    pub(crate) fn part_beside(
        &self,
        part: &crate::flat::FilledPart,
        beside: &std::path::Path,
    ) -> Result<crate::flat::FilledPart> {
        let root = self.parts.root_for(beside);
        if !self.parts.is_apart(part, root) {
            return Ok(part.clone());
        }
        let copy = self.parts.bring(part, root, |bytes| {
            let need = crate::ledger::Need {
                staging: 0,
                output: bytes,
                pins: Vec::new(),
            };
            self.ledger.background(root, &need).ok()
        })?;
        copy.ok_or_else(|| EngineError::ArtifactUnavailable {
            what: format!(
                "a copy of the filled memory part {} in {}",
                part.path.display(),
                root.display()
            ),
            location: snafu::location!(),
        })
    }

    /// The image that `plan` offers a restore, under its lease, before the start's admission. An
    /// image, or its filled part, that went between the two is not offered again: `plan` is asked
    /// anew, and the restore maps what else the node holds. One that finds each of its offers gone
    /// fails, retryable.
    pub(crate) fn plan_and_lease(
        &self,
        plan: &dyn Fn() -> Option<crate::flat::Offer>,
    ) -> Result<Option<LeasedImage>> {
        const TRIES: usize = 3;
        let mut gone = None;
        for _ in 0..TRIES {
            let Some(offer) = plan() else {
                return Ok(None);
            };
            if let Some((lease, image)) = self.lease_flat(&offer)? {
                return Ok(Some(LeasedImage {
                    offer,
                    lease,
                    image,
                }));
            }
            gone = Some(offer.id);
        }
        Err(EngineError::ArtifactUnavailable {
            what: format!(
                "each flat memory image that the restore chose went before it was held, {} last",
                gone.map_or_else(String::new, |id| id.to_string())
            ),
            location: snafu::location!(),
        })
    }

    /// Takes the lease of the image `offer`; none where the image or its filled part is gone. A
    /// filled part on another filesystem than the image is copied beside the image first.
    pub(crate) fn lease_flat(
        &self,
        offer: &crate::flat::Offer,
    ) -> Result<Option<(crate::flat::FlatLease, crate::flat::MappedImage)>> {
        let mut mapped = crate::flat::MappedImage::of(offer);
        let mut leased = self.flat.lease(offer.id);
        // Both are held where they lie before the part is looked at: an eviction took it whole.
        let part = match (&leased, &mut mapped.part) {
            (Some(_), Some(part)) => Some((self.parts.lease(part), part)),
            _ => None,
        };
        if let Some((held, part)) = part {
            leased = match held {
                Some(_held) => {
                    *part = self.part_beside(part, &offer.image)?;
                    leased
                        .zip(self.parts.lease(part))
                        .map(|(lease, part)| lease.with_part(part))
                }
                None => None,
            };
        }
        if leased.is_none() {
            METRICS.flat_memory_misses_total.inc();
            tracing::debug!(image = %offer.id, "a flat memory image, or its filled part, went before a restore held it");
        }
        Ok(leased.map(|lease| (lease, mapped)))
    }

    /// Holds the launch release of a VMM a capture ends until the guard drops, after the seal
    /// retained what the VMM wrote: the layout the seal reads stays while the VMM exits.
    pub(crate) fn hold_release(&self, backend_id: BackendId) -> ReleaseHold<'_, D> {
        let held = self.live.hold_release(&backend_id);
        ReleaseHold {
            core: self,
            backend_id: held.then_some(backend_id),
        }
    }

    /// Ends a VM and gives its handle up once the VMM exited. `Ok` proves no VM runs; a failure
    /// gives the handle back where the VM may still exist.
    // A failure carries the handle back with its error: the rare path pays the size.
    #[allow(clippy::type_complexity, clippy::result_large_err)]
    pub(crate) fn end_vm(
        &self,
        operation: OperationId,
        live: LiveVm<D::Vm>,
    ) -> std::result::Result<(), (Option<LiveVm<D::Vm>>, EngineError)> {
        let LiveVm {
            vm,
            backend_id,
            generation,
            hooks,
        } = live;
        match self.driver.kill(operation, vm) {
            Ok(_) => {
                self.note_ended(backend_id);
                Ok(())
            }
            Err(back) => {
                let handle = back.vm.map(|vm| LiveVm {
                    vm,
                    backend_id,
                    generation,
                    hooks,
                });
                if handle.is_none() {
                    // No VM remains to address.
                    self.note_ended(backend_id);
                    return Ok(());
                }
                let error = crate::error::DriverSnafu { operation: "kill" }.into_error(back.error);
                Err((handle, error))
            }
        }
    }

    /// Ends a run's VM for a kill: `SIGKILL`, and no wait for the exit. A VMM not yet exited
    /// ends the run logically: its handle is kept until its exit, which releases its launch and
    /// handle, and the answer names the VMM, whose exit the caller's commit keeps the run's CPU
    /// and memory charged to. A killed VMM's exit waits on the host kernel's end of its VM, which
    /// every VMM's end takes in turn, so a wait here would bound a burst of kills by the burst.
    /// A signal that cannot be sent gives the handle back.
    // A failure carries the handle back with its error: the rare path pays the size.
    #[allow(clippy::type_complexity, clippy::result_large_err)]
    pub(crate) fn kill_vm(
        &self,
        operation: OperationId,
        live: LiveVm<D::Vm>,
    ) -> std::result::Result<Option<BackendId>, (Option<LiveVm<D::Vm>>, EngineError)> {
        if let Err(error) = self.driver.end(operation, &live.vm) {
            let error = crate::error::DriverSnafu { operation: "end" }.into_error(error);
            return Err((Some(live), error));
        }
        if self
            .driver
            .wait_ended(&live.vm, std::time::Duration::ZERO)
            .is_none()
        {
            let backend_id = live.backend_id;
            tracing::debug!(%backend_id, "a killed VMM has not exited yet; its run ends, its release waits for its exit");
            self.live.outlive(live);
            // An exit between the look and the keep finds no handle: take it back here.
            if let Some((live, _)) = self.live.take_outliving(&backend_id, |live| {
                self.driver
                    .wait_ended(&live.vm, std::time::Duration::ZERO)
                    .is_some()
            }) {
                return self.end_vm(operation, live).map(|()| None);
            }
            return Ok(Some(backend_id));
        }
        self.end_vm(operation, live).map(|()| None)
    }

    /// Releases the kept handle of a VMM that outlived its `SIGKILL`, once it exited; an exit
    /// that came later than the kill exit bound after the signal is logged.
    pub(crate) fn release_outlived(&self, backend_id: &BackendId) {
        let Some((live, kept)) = self.live.take_outliving(backend_id, |_| true) else {
            return;
        };
        if kept > self.settings.kill_exit_bound {
            METRICS.launch_release_slow_exits_total.inc();
            tracing::warn!(
                %backend_id,
                after_ms = u64::try_from(kept.as_millis()).unwrap_or(u64::MAX),
                "a killed VMM exited long after its SIGKILL"
            );
        }
        if let Err((_, error)) = self.end_vm(OperationId::new_create(), live) {
            tracing::warn!(%backend_id, %error, "an exited VMM's handle was not released");
        }
    }

    /// The error of a subsystem's failure.
    pub(crate) fn subsystem(
        subsystem: &'static str,
        what: &'static str,
        error: agentrun_error::BoxError,
    ) -> EngineError {
        // A placement refusal of the assembly answers as itself, not as the subsystem's failure.
        if let Some(refusal) = error
            .inner()
            .as_any()
            .downcast_ref::<EngineError>()
            .and_then(EngineError::placement_refusal)
        {
            return refusal;
        }
        SubsystemSnafu { subsystem, what }.into_error(error)
    }
}

/// A flat memory image that a restore holds from its plan on.
#[derive(Debug)]
pub(crate) struct LeasedImage {
    /// What the plan offered.
    pub(crate) offer: crate::flat::Offer,
    /// The hold on it.
    pub(crate) lease: crate::flat::FlatLease,
    /// What the restore maps.
    pub(crate) image: crate::flat::MappedImage,
}

/// A seal's hold on its VMM's launch release: the launch of a VMM that exited while it held is
/// released when it drops.
pub(crate) struct ReleaseHold<'a, D: Driver + 'static> {
    core: &'a Core<D>,
    backend_id: Option<BackendId>,
}

impl<D: Driver + 'static> Drop for ReleaseHold<'_, D> {
    fn drop(&mut self) {
        let Some(backend_id) = self.backend_id.take() else {
            return;
        };
        if let Some(launch) = self.core.live.let_release(&backend_id) {
            self.core.release_launch(backend_id, launch);
            self.core.live.is_released(&backend_id);
        }
    }
}

fn unreachable_book<R>() -> R {
    // The engine checks at its build that the store's book is its own.
    panic!("the node store's ledger book is not the engine's")
}

use snafu::IntoError;

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
