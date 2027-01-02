//! The control process's engine.
//!
//! - [`Engine`]: what every part of the node reaches for (the node store, the VMM driver, the
//!   guest link, the node's identity, the capacity and launch ledgers) and the lifecycle calls.
//!   Every call is synchronous and runs in a [`Lane`] on a blocking thread.
//! - The engine's primitives order every change to a sandbox: the per-sandbox lock
//!   ([`SandboxLocks`], [`Access`], the [`RecoveryGate`]), the operation journal (each mutation
//!   journals its intent with the state it moves to, in one transaction, before its first side
//!   effect), and the start guards ([`StartGuard`]): nothing durable before a start is planned and
//!   admitted, and what a start holds goes back at once unless a VM may exist.
//! - The state machines: create by boot and by restore, kill, pause, a node's own pause, local
//!   resume, snapshot, rollback, resize, touch, expiry and quarantine, cancel of a create, delete
//!   of a row, the VMM exit watch and the agent probe.
//! - The [`AdmissionFence`], [`NodeIdentity`] and the owner lease key, background work, and the
//!   restart: inventory adopts every VMM whose owner claim verifies and names its row's run,
//!   finishes or unwinds every operation a crash interrupted, and the settling phase asks each
//!   adopted guest before the node serves.
//! - Subsystems sit behind traits ([`subsystems`]) and call only the engine's primitives; the
//!   restore path sits above them, the entry points above restore, recovery on top.
//! - The egress worker supervisor ([`egress`]): groups, assignment, versions and spares, the
//!   processes started through the binary's launcher.
//! - The flat memory catalog ([`flat`]): the images a restore maps as its memory with no device,
//!   reconciled once at the restart, leased for each VMM that maps one, and evicted by the disk
//!   guard on the lifecycle sweep.
//! - The maintenance ledger: the bytes the node's maintenance jobs hold on each filesystem, and
//!   the room they are admitted by.

#![forbid(unsafe_code)]

mod android_guest;
mod background;
mod clock;
pub mod egress;
mod engine;
mod entry;
mod envd;
mod error;
pub mod flat;
mod guest_settings;
mod host_cpu;
mod hot;
mod hydrated;
mod kp;
mod ledger;
mod metrics;
mod placement;
pub mod policies;
pub mod progress;
mod recovery;
mod restore;
mod sentry_ends;
mod service_guest;
mod settings;
mod store_sizes;
pub mod subsystems;
mod usage_series;
pub mod versions;
mod wakes;

pub use agentrun_node_store::{DiagnosticsRange, StoredSample, StoredSentry};
pub use agentrun_publication::ChainBase;
pub use background::{
    Background, MEMORY_SAMPLE_PERIOD, parse_meminfo, parse_memory_stall, read_host_memory,
};
pub use clock::{Clock, ManualClock, SystemClock};
pub use engine::{
    AcceptedCreate, Access, AdmissionFence, AttemptGuard, AttemptJoin, Attempts, CHECKPOINT_KIND,
    Cancels, CheckpointRecord, DrainProgress, Engine, EngineBook, EngineParts, Entered,
    ErrorRecord, Exit, FenceReason, GateState, HandoffRecord, HeldStock, HostStanding, Intent,
    Lane, LaneError, LaneKind, Lanes, Moves, NodeIdentity, OWNER_KEY_FILE, OperationRequest,
    OwnPauseRetry, Phase, PlacedCreate, ProbeState, Received, RecoveryGate, RestorePlace,
    RoomStanding, RootfsSection, RowTally, SNAPSHOT_KIND, SandboxGuard, SandboxLocks, StartGuard,
    Starts, StockClaim, StockCount, StockView, TimingSection, UnrecordedKill, UnrecordedKills,
    WarmStock, load_or_create_owner_key, random_bytes, scratch_mib_of,
};
pub use entry::claims;
pub use entry::disk_versions::{
    AmendVersion, IDLE_STORE, TakeTurn, TakeTurns, TakeVersion, VersionPage, VersionView,
    WRITE_BACK_BOUND,
};
pub use entry::encode::{EncodeRecord, SelectedObject, SelectedRecord};
pub use entry::prove_pool;
pub use entry::pushed_tools;
pub use entry::version_imports::{DurableObject, DurableVersion, VersionImport};
pub use entry::{
    ARTIFACT_PLACEHOLDER, ArchiveOwner, ArchivePlan, ArchiveReport, ArchiveStage, ArchivedLease,
    CancelOutcome, CarriedFile, Command, CondemnationMode, CondemnedObject, CreateOutcome,
    CreateRequest, DiagnosticsAsk, DiscardOutcome, DiskSettleReport, DrainReport, FenceOutcome,
    ForkOutcome, ForkRequest, FreeDisk, GuestKit, HandoffFailure, HandoffOutcome, HeldCondemnation,
    JobPhase, KillOutcome, LifecyclePatch, LifecyclePolicy, MAX_POLICY_BUDGET, MAX_PREPARATIONS,
    Mutation, NetworkBinding, PatchRequest, PauseRequest, PolicyUpdate, PublicationKind,
    PublicationOrder, PublicationStatus, RegisterOutcome, ReliefReport, RemoteCheckpoint,
    RemoteDisk, ReplicaReport, ReplicaStage, ResizeOutcome, ResizeRequest, RestoreStatus,
    RollbackRequest, RootSet, RoundPrefetch, RoundPrefetched, RowNetwork, SandboxView,
    SnapshotOutcome, SnapshotRequest, StandingBinding, StandingSlot, StartOptions, StartSource,
    StatedNetwork, StockBuild, SweepReport, TakeRequest, TemplateDisk, TemplateIdentity,
    TemplatePull, TemplateRegistration, WarmBuildRequest, WarmFailure, WarmKillOutcome,
    WarmProbeReport, WarmProfile, accepts, check_template_name, configured_registrations,
    hold_registered_files, is_stock, restate_bindings, row_diagnostics, row_kept_versions,
    row_live_mounts, row_network, row_toolkits, standing_bindings, standing_slots,
};
pub use entry::{
    ApplicationRestartRequest, ApplicationView, BindingPhase, BindingView, BuildImages,
    ConfiguredDrive, CutDisk, DaemonFigures, EnvironmentChange, EnvironmentUpdate, EnvironmentView,
    ExportEntry, ExportRequest, ExportsView, GuestBase, GuestMetrics, GuestSentry,
    GuestSentryLauncher, ImageFacts, InboundNeeds, LayerPlan, LayerReport, PUBLICATIONS_AT_ONCE,
    PinnedTools, PoolPin, PublishTools, RegisteredRoot, RegisteredTemplate, ResumeRequest,
    SnapshotView, StartupBuildSettings, StartupCheckpoint, TemplateOrder, ToolkitImageRef,
    ToolkitMode, ToolkitMount, ToolkitStart, UsageView, boots_kernel_of, check_environment,
    check_firmware, checkpoint_format_of, daemon_of, kernel_switcher, node_runtime, node_tenant,
    read_reference, read_registered, read_tools_drive, restore_format_of, resume_size,
    sentry_boot_line, sentry_of, toolkits,
};
pub use entry::{BUILD_GRACE, StartupPrime, build_lifecycle, build_work};
pub use entry::{CUSTODY_PAGE, CustodyPhase, CustodyReport, STALE_IMPORT, Settlement, UNADOPTED};
pub use entry::{DistributionLevel, FlatAsk, HYDRATION_TICK, HeldStartup, HydrationReport};
pub use entry::{HELD_FIRST_RETRY, HELD_MOST_RETRY};
pub use entry::{HeadStore, MaintenanceReport, RootfsAccepted, RootfsDisposition, RootfsSettings};
pub use entry::{RootHolding, RootImage, RootShape, StartupHolding};
pub use envd::{
    CapturedEnvd, CommandAnswer, EnvdDefaults, EnvdRun, QUALIFIED_DAEMONS, check_release,
};
pub use error::{EngineError, RECOVERING_RETRY_AFTER, Result, refusal_code};
pub use guest_settings::GuestSettings;
pub use host_cpu::{CpuAverage, CpuTicks, HostCpu, parse_cpu_ticks, read_host_cpu};
pub use kp::{Crash, Point};
pub use metrics::{
    BackingEnd, CreateRefusal, EngineMetrics, EnvdClosed, EnvdPart, EnvdStart, EnvdTimed,
    FactPlane, METRICS, NodePhases, OperationLabel, PHASES, PhaseLabel, PolicyReadSource,
    RemoteHealthLabel, ReplicaOutcome, ReportKind, RosterWrite, RowState, SentryEndLabel,
    SlowStartLine, StartupFillState, TemplateTargetState, Timeline, VersionDropLabel,
};
pub use placement::TicketRequest;
pub use recovery::finish::FinishReport;
pub use recovery::{InventoryReport, SettleReport};
pub use settings::{
    DiagnosticsSettings, EngineSettings, LaneBounds, MemoryPressureSettings, SizeBounds,
};
pub use subsystems::shared_work::image_helpers;
pub use wakes::{WAKES_FOR_A_PLACE, answer_wakes};

#[cfg(test)]
#[path = "testing.test.rs"]
mod testing;

#[cfg(test)]
#[path = "model.test.rs"]
mod model;

#[cfg(test)]
#[path = "scenarios.test.rs"]
mod scenarios;

#[cfg(test)]
#[path = "hook_flows.test.rs"]
mod hook_flows;

#[cfg(test)]
#[path = "writes.test.rs"]
mod writes;
