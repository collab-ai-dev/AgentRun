//! The entry points: every lifecycle call of the engine, each a state machine over the engine's
//! primitives and the restore path. Each call is synchronous; a transport runs it in its lane.

pub(crate) mod admit;
pub(crate) mod archive;
pub(crate) mod archive_tasks;
pub(crate) mod authority;
mod cancel;
pub(crate) mod capture;
pub(crate) mod capture_mounts;
pub(crate) mod carried_policy;
mod carried_scratch;
mod carried_start;
pub mod claims;
pub(crate) mod condemn;
pub(crate) mod create;
pub(crate) mod custody;
pub(crate) mod death;
mod decoded;
#[cfg(test)]
pub(crate) use decoded::decode_chain;
pub(crate) mod delete;
pub(crate) mod diagnostics;
pub(crate) mod disk_pause;
pub(crate) mod disk_plan;
pub(crate) mod disk_settle;
pub mod disk_versions;
pub(crate) mod encode;
pub(crate) mod ended;
pub(crate) mod environment;
pub(crate) mod epoch;
mod exports;
pub(crate) mod failures;
pub(crate) mod flat_build;
pub(crate) mod fork;
pub(crate) mod going_back;
mod guest_operations;
pub(crate) mod handoff;
pub(crate) mod held;
pub(crate) mod holding;
pub(crate) mod home;
pub(crate) mod host_bytes;
pub(crate) mod hydration;
mod idle_hold;
mod image_evict;
pub(crate) mod image_uses;
mod kill;
pub(crate) mod maintenance;
pub(crate) mod memory_bases;
pub(crate) mod memory_start;
pub(crate) mod network_mend;
pub(crate) mod owed_encodes;
pub(crate) mod own_pauses;
pub(crate) mod owners;
pub(crate) mod paged;
mod patch;
pub(crate) mod pause;
pub(crate) mod policy_update;
mod prefetch;
mod prepare;
mod prime;
pub(crate) mod probe;
pub(crate) mod publish;
pub(crate) mod publish_memory;
pub(crate) mod publish_template;
pub(crate) mod publish_work;
pub(crate) mod pull;
pub mod pushed_tools;
mod reads;
pub(crate) mod recorder;
pub(crate) mod register;
pub(crate) mod registered;
pub(crate) mod relief;
pub(crate) mod remote;
pub(crate) mod replica;
pub(crate) mod replica_tasks;
mod resize;
pub(crate) mod resume;
pub(crate) mod resume_mounts;
mod rollback;
pub(crate) mod rootfs_cut;
pub(crate) mod rootfs_result;
pub(crate) mod round_disk;
pub(crate) mod round_part;
pub(crate) mod rounds;
pub(crate) mod served_hold;
pub(crate) mod slots;
pub(crate) mod snapshot;
mod startup;
mod stopped_guests;
mod sweep;
mod toolkit_flights;
pub mod toolkits;
mod touch;
pub(crate) mod trim;
pub(crate) mod unarchive;
mod version_clones;
pub mod version_imports;
mod version_index;
mod version_uploads;
pub(crate) mod versioned;
pub(crate) mod warm;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::{MemResize, SandboxClass, SandboxLimits, Size, VcpusResize};
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, ExecutionId, InstanceId, OperationId, SandboxId,
    SemanticDigest,
};
use agentrun_mounts::Unattended;
use agentrun_node_store::{ExpiryAction, NodeState, SandboxEntry, ServedFrom};
use agentrun_vmm_driver::Driver;

pub use admit::{
    NetworkBinding, RowNetwork, StandingBinding, StandingSlot, StatedNetwork, restate_bindings,
    row_network, standing_bindings, standing_slots,
};
pub use archive::{ArchiveOwner, ArchivePlan, ArchiveReport, ArchiveStage};
pub use cancel::CancelOutcome;
pub use condemn::{CondemnationMode, CondemnedObject, HeldCondemnation};
pub use custody::{CUSTODY_PAGE, CustodyPhase, CustodyReport, STALE_IMPORT, Settlement, UNADOPTED};
pub use diagnostics::{DiagnosticsAsk, DrainReport, row_diagnostics};
pub use disk_settle::DiskSettleReport;
pub use environment::{
    ApplicationRestartRequest, ApplicationView, EnvironmentChange, EnvironmentUpdate,
    EnvironmentView, check_entries as check_environment,
};
pub use exports::ExportRequest;
pub use flat_build::{FLAT_BUILD_TICK, FlatBuildReport};
pub use fork::{ForkOutcome, ForkRequest};
pub use handoff::{HandoffFailure, HandoffOutcome, InboundNeeds};
pub use held::{HELD_FIRST_RETRY, HELD_MOST_RETRY};
pub use holding::{RootHolding, RootImage, RootShape, StartupHolding};
pub use hydration::{DistributionLevel, FlatAsk, HYDRATION_TICK, HeldStartup, HydrationReport};
pub use kill::KillOutcome;
pub use maintenance::{HeadStore, MaintenanceReport};
pub use patch::{LifecyclePatch, PatchRequest};
pub use policy_update::{MAX_BUDGET as MAX_POLICY_BUDGET, MAX_PREPARATIONS, PolicyUpdate};
pub use prefetch::{RoundPrefetch, RoundPrefetched};
pub use prepare::{BUILD_GRACE, build_lifecycle, build_work};
pub use prime::StartupPrime;
pub use publish::{JobPhase, PublicationKind, PublicationOrder, PublicationStatus};
pub use publish_template::{
    CutDisk, LayerPlan, LayerReport, PUBLICATIONS_AT_ONCE, PublishTools, TemplateOrder,
};
pub use pull::{TemplateDisk, TemplatePull, hold_registered_files};
pub use pushed_tools::prove_pool;
pub use reads::{
    BindingPhase, BindingView, DaemonFigures, ExportEntry, ExportsView, GuestMetrics, GuestSentry,
    GuestSentryLauncher, SnapshotView, UsageView,
};
pub use register::{
    ConfiguredDrive, GuestBase, GuestKit, RegisterOutcome, TemplateIdentity, TemplateRegistration,
    check_firmware, check_template_name, configured_registrations, kernel_switcher, node_runtime,
    read_tools_drive, sentry_boot_line, sentry_of,
};
pub use registered::{
    PinnedTools, PoolPin, RegisteredRoot, RegisteredTemplate, boots_kernel_of,
    checkpoint_format_of, daemon_of, read_reference, read_registered, restore_format_of,
};
pub use relief::{FreeDisk, ReliefReport};
pub use remote::{ARTIFACT_PLACEHOLDER, CarriedFile, RemoteCheckpoint, RemoteDisk};
pub use replica::{ReplicaReport, ReplicaStage};
pub use resume::{ResumeRequest, resume_size};
pub use rootfs_cut::{RootfsAccepted, RootfsDisposition, RootfsSettings};
pub use slots::row_live_mounts;
pub(crate) use startup::shed_steps;
pub use startup::{BuildImages, ImageFacts, StartupBuildSettings, StartupCheckpoint, node_tenant};
pub use sweep::SweepReport;
pub use toolkits::{ToolkitImageRef, ToolkitMode, ToolkitMount, ToolkitStart, row_toolkits};
pub use unarchive::{DiscardOutcome, FenceOutcome, RestoreStatus};
pub use versioned::row_kept_versions;
pub use warm::{
    StockBuild, TakeRequest, WarmBuildRequest, WarmFailure, WarmKillOutcome, WarmProbeReport,
    WarmProfile, is_stock,
};

pub(crate) use kill::{EndRecord, end_run, end_run_as};
pub(crate) use stopped_guests::StoppedGuests;
pub(crate) use warm::RefillWaits;

use crate::clock::after_secs;
use crate::engine::{Core, Engine, next_generation};
use crate::error::{EngineError, NotFoundSnafu, Result, StaleRunSnafu};

/// A command a row's state accepts or refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Kill.
    Kill,
    /// Pause.
    Pause,
    /// Local resume.
    Resume,
    /// Snapshot.
    Snapshot,
    /// Rollback.
    Rollback,
    /// Resize.
    Resize,
    /// Touch.
    Touch,
    /// Patch of labels and lifecycle.
    Patch,
    /// Cancel of a create.
    CancelCreate,
    /// Delete of an ended row.
    DeleteRow,
    /// Get.
    Get,
}

impl Command {
    /// Every command.
    pub const ALL: [Command; 11] = [
        Command::Kill,
        Command::Pause,
        Command::Resume,
        Command::Snapshot,
        Command::Rollback,
        Command::Resize,
        Command::Touch,
        Command::Patch,
        Command::CancelCreate,
        Command::DeleteRow,
        Command::Get,
    ];

    /// The command's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Command::Kill => "kill",
            Command::Pause => "pause",
            Command::Resume => "resume",
            Command::Snapshot => "snapshot",
            Command::Rollback => "rollback",
            Command::Resize => "resize",
            Command::Touch => "touch",
            Command::Patch => "patch",
            Command::CancelCreate => "cancel-create",
            Command::DeleteRow => "delete",
            Command::Get => "get",
        }
    }
}

/// Whether a row in `state` accepts `command`; every other command answers
/// `lifecycle_conflict`. A kill of an ended row answers `not_held` instead; a cancel of a create
/// answers every state, `ready` or `ended`.
pub fn accepts(state: NodeState, command: Command) -> bool {
    use Command as C;
    use NodeState as S;
    match command {
        C::Get | C::CancelCreate => true,
        C::Kill => !matches!(state, S::Ended),
        C::DeleteRow => matches!(state, S::Ended),
        C::Pause | C::Patch => matches!(state, S::Running | S::Paused),
        // A resume of a running sandbox answers what runs.
        C::Resume => matches!(state, S::Running | S::Paused | S::Archiving),
        C::Snapshot | C::Rollback | C::Resize | C::Touch => matches!(state, S::Running),
    }
}

/// Where a create starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartSource {
    /// A boot of a registered template.
    Template {
        /// The template reference.
        reference: String,
    },
    /// A restore of a checkpoint the node holds: a snapshot or a startup checkpoint.
    Checkpoint {
        /// The checkpoint.
        artifact_id: ArtifactId,
    },
    /// A restore of a node-configured template's startup checkpoint: `snapshot_not_ready`
    /// until one was built.
    Startup {
        /// The template.
        template: String,
    },
}

/// The lifecycle policy a create runs under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecyclePolicy {
    /// The running time; none takes the node's default on a standalone node.
    pub ttl_secs: Option<u64>,
    /// What the deadline does.
    pub on_expiry: ExpiryAction,
    /// The pause kind an expiry's pause takes.
    pub expiry_pause_kind: Option<String>,
    /// Whether a connection resumes a paused sandbox.
    pub auto_resume: bool,
    /// The idle time after which the node pauses the sandbox; 0 disables it.
    pub idle_timeout_secs: Option<u64>,
}

impl LifecyclePolicy {
    /// The captures it asks of a sandbox with no user present, its replica rounds of
    /// `replica_period_secs` beside. The idle pause a node adds by its own default is none of
    /// them: the node leaves out a sandbox that it may not capture so.
    pub(crate) fn unattended(&self, replica_period_secs: Option<u64>) -> Unattended {
        Unattended {
            expiry_pause: self.on_expiry == ExpiryAction::Pause,
            idle_pause: self.idle_timeout_secs.is_some_and(|secs| secs > 0),
            replicas: replica_period_secs.is_some(),
        }
    }
}

impl Default for LifecyclePolicy {
    fn default() -> Self {
        LifecyclePolicy {
            ttl_secs: None,
            on_expiry: ExpiryAction::Kill,
            expiry_pause_kind: None,
            auto_resume: true,
            idle_timeout_secs: None,
        }
    }
}

/// A create, by boot or by restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateRequest {
    /// The attempt's sandbox ID.
    pub sandbox_id: SandboxId,
    /// The create's placement operation (a managed create).
    pub placement_operation_id: Option<OperationId>,
    /// The incarnation the request targets.
    pub target_instance: Option<InstanceId>,
    /// The last instant, Unix milliseconds on this node's clock, at which it may be admitted.
    pub not_after_ms: Option<i64>,
    /// The attempt's budget, counted from receipt.
    pub budget: Duration,
    /// The create's semantic digest, for a replay.
    pub digest: SemanticDigest,
    /// Where it starts from.
    pub source: StartSource,
    /// The size; none takes the template's.
    pub size: Option<Size>,
    /// The vCPU maximum a resizable boot is built with.
    pub vcpus_resize: Option<VcpusResize>,
    /// The memory maximum a boot is built with.
    pub mem_resize: Option<MemResize>,
    /// The sandbox class.
    pub class: SandboxClass,
    /// The sandbox's limits.
    pub limits: SandboxLimits,
    /// The lifecycle policy.
    pub lifecycle: LifecyclePolicy,
    /// The tenant's labels.
    pub labels: BTreeMap<String, String>,
    /// The tenant's metadata.
    pub metadata: BTreeMap<String, String>,
    /// A writable disk larger than the template's, in MiB.
    pub disk_mib: Option<u64>,
}

/// A start of a VM that somebody waits for: a create, a resume, a rollback, a take of frozen
/// stock or a restore that a restarted node makes. The VMM pool's refill and the network's slot
/// stock make way for it from [`HotWork::begin`] to its drop. A build of warm stock takes none.
pub(crate) struct HotWork<'a, D: agentrun_vmm_driver::Driver> {
    driver: &'a D,
    network: &'a dyn crate::subsystems::NetworkPlane,
}

impl<'a, D: agentrun_vmm_driver::Driver> HotWork<'a, D> {
    /// Begins a start on `core`'s driver and network.
    pub(crate) fn begin(core: &'a crate::engine::Core<D>) -> Self {
        core.driver.begin_hot_work();
        core.network.start_began();
        HotWork {
            driver: &core.driver,
            network: &*core.network,
        }
    }
}

impl<D: agentrun_vmm_driver::Driver> Drop for HotWork<'_, D> {
    fn drop(&mut self) {
        self.driver.end_hot_work();
        self.network.start_ended();
    }
}

/// What a start or a take carries beside its request: the live mounts it binds, the network its
/// egress is admitted under, and the environment a take's application restart delivers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartOptions {
    /// The request's live mounts.
    pub mounts: crate::subsystems::LiveMounts,
    /// What the start says of disk versions: whether they may have the root, and the rules. A
    /// data disk that keeps versions is one of the mounts.
    pub disk_versions: Option<agentrun_domain::DiskVersionsSpec>,
    /// The version that the data disk begins as, where the origin has it: read by a node that
    /// has no file of the version.
    pub durable_version: Option<version_imports::DurableVersion>,
    /// The network the run's egress is admitted under; none admits no native egress.
    pub network: Option<NetworkBinding>,
    /// The node does not reach now what the run's network needs of it: no stock serves a take.
    pub network_unreached: bool,
    /// The environment a take's application restart delivers to the guest.
    pub environment: BTreeMap<String, String>,
    /// An archived resume's restore: the tenancy the anchor's resume gave this node and the
    /// lease it holds the restore under.
    pub archived: Option<ArchivedLease>,
    /// The start is a fork child its coordinator placed here: it waits at the restore gate for
    /// a place, within its budget, where a restore would be refused.
    pub fork_child: bool,
    /// The caller holds the start's place in the restore gate ([`Engine::hold_restore`]), which
    /// it took before the start waited for its lane.
    pub place_held: bool,
    /// The tenant's archive target as the start names it (an origin, or `none`): a pause of
    /// the sandbox carries it.
    pub archive_target: Option<String>,
    /// The delay after a pause's seal at which the node archives the sandbox itself: the
    /// tenant's archive delay, which a node's own pause carries.
    pub archive_after_secs: Option<u64>,
    /// Whether the guest's memory guard ends processes early; none keeps the guest's default.
    /// A guest told otherwise is told once it is ready.
    pub early_kill: Option<bool>,
    /// When the guest gives back its caches while its workload rests; none is never.
    pub idle_reclaim: Option<agentrun_domain::IdleReclaimAsk>,
    /// A restore replaces the template's application once its guest is ready, under the
    /// start's environment: a replacement that is not ready fails the start.
    pub restart_application: bool,
    /// The period of the run's replica rounds; none protects the run by no replica.
    pub replica_period_secs: Option<u64>,
    /// An archived restore installs the checkpoint and keeps the sandbox paused (a paused
    /// handoff's target).
    pub activation_pause: bool,
    /// The migration whose inbound hold keeps the room of this restore.
    pub inbound_hold: Option<agentrun_identity::Uuid>,
    /// The running deadline a moved run keeps, Unix milliseconds; none starts the run's TTL now.
    pub deadline_ms: Option<i64>,
    /// When the sandbox that a restore starts again was created, Unix milliseconds; none for a
    /// sandbox that this start creates.
    pub created_at_ms: Option<i64>,
    /// The recording of the guest's diagnostics the create asks for; none records nothing.
    pub diagnostics: Option<DiagnosticsAsk>,
    /// The start's toolkit mounts and export path, served over the native network.
    pub toolkits: toolkits::ToolkitStart,
    /// The start a registered template's version carries, in the template start's shape: a
    /// boot launches its application and hands its hooks over. None takes the start of the
    /// template the node's configuration registered.
    pub start: Option<serde_json::Value>,
    /// The SDK daemon that a restored sandbox ran where it was saved: the restored one runs it
    /// too, whether or not this node holds the start of its template.
    pub envd: Option<crate::envd::EnvdDefaults>,
    /// The mount slots a registered template's version declares: a boot holds a placeholder at
    /// each fixed path. The create's mounts arrive bound to them. A template the node's
    /// configuration registered has its own.
    pub slots: agentrun_domain::MountSlots,
    /// The root realizations the start allows.
    pub roots: RootSet,
    /// What the sandbox is to the node, which its row records: a startup build's sandbox is a
    /// `build`, which a restart of the control process ends. None for a tenant's sandbox.
    pub role: Option<agentrun_node_store::SandboxRole>,
}

/// The root realizations a start allows: a disk the publication stores as a chain is served by
/// the remote process where `served` is allowed and the node serves, else laid out where
/// `assembled` is allowed, else refused. A disk the closure holds as a file is either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RootSet {
    /// The remote process may serve the root from its devices.
    pub served: bool,
    /// The node may lay the root out from the layers it holds or fetches.
    pub assembled: bool,
}

impl Default for RootSet {
    /// Both, as a start that names none allows.
    fn default() -> Self {
        RootSet {
            served: true,
            assembled: true,
        }
    }
}

impl RootSet {
    /// The set's subject in a refusal: its realizations, sorted and joined by `,`.
    pub fn subject(self) -> String {
        match (self.assembled, self.served) {
            (true, true) => "assembled,served",
            (true, false) => "assembled",
            (false, true) => "served",
            (false, false) => "",
        }
        .to_owned()
    }
}

/// The tenancy and the lease of an archived resume's restore on its target node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArchivedLease {
    /// The tenancy the restored run starts at.
    pub tenancy: agentrun_identity::Tenancy,
    /// When the restore's lease ends, Unix milliseconds on this node's clock.
    pub lease_until_ms: i64,
    /// The restored run's execution, derived from the attempt; none mints one.
    pub execution: Option<agentrun_identity::ExecutionId>,
}

impl StartOptions {
    /// Whether a boot may stand on the devices that serve its template. A disk that keeps versions
    /// stands on files: its versions are laid out under other sandboxes.
    pub fn stands_on_devices(&self) -> bool {
        let versioned = (self.mounts.mounts.iter())
            .filter_map(|mount| mount.scratch())
            .any(|disk| disk.versioned());
        self.roots.served && self.disk_versions.is_none() && !versioned
    }

    /// What the start brought along of `version`, where the origin has it.
    pub(crate) fn durable_of(
        &self,
        version: agentrun_identity::DiskVersionId,
    ) -> Option<&version_imports::DurableVersion> {
        (self.durable_version.as_ref()).filter(|durable| durable.version == version)
    }

    /// Whether the start binds nothing beside its request.
    pub fn is_empty(&self) -> bool {
        self.mounts.is_empty()
            && self.network.is_none()
            && self.environment.is_empty()
            && self.archived.is_none()
            && self.archive_target.is_none()
            && self.archive_after_secs.is_none()
            && self.early_kill.is_none()
            && self.idle_reclaim.is_none()
            && !self.restart_application
            && self.diagnostics.is_none()
            && self.disk_versions.is_none()
            && self.toolkits.is_empty()
            && self.start.is_none()
            && self.roots == RootSet::default()
    }
}

/// What a create answered.
#[derive(Clone, Debug)]
pub struct CreateOutcome {
    /// The ready sandbox.
    pub sandbox: SandboxView,
    /// How it was served.
    pub served_from: ServedFrom,
    /// Whether the answer is a replay of a create that ran before.
    pub replayed: bool,
}

/// A mutation's identity: its operation and semantic digest, and the run it names where the
/// caller names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mutation {
    /// The operation.
    pub operation_id: OperationId,
    /// The request's semantic digest.
    pub digest: SemanticDigest,
    /// The run the request names, for an internal call; a public request names none.
    pub run: Option<ExecutionId>,
}

/// A pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// Keep the disk alone.
    pub filesystem_only: bool,
    /// The guest drops its clean page cache first.
    pub drop_page_cache: bool,
    /// The bound of the guest's `before_checkpoint` hook.
    pub hook_timeout_ms: Option<u64>,
    /// An archived pause or an archive delay.
    pub archived: bool,
}

/// A snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The bound of the guest's `before_checkpoint` hook.
    pub hook_timeout_ms: Option<u64>,
}

/// What a snapshot answered.
#[derive(Clone, Debug)]
pub struct SnapshotOutcome {
    /// The sealed checkpoint.
    pub artifact_id: ArtifactId,
    /// The sandbox, running on.
    pub sandbox: SandboxView,
}

/// A rollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollbackRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The sandbox's own checkpoint it restores.
    pub artifact_id: ArtifactId,
}

/// A resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The target vCPUs; none keeps the current.
    pub vcpus: Option<u32>,
    /// The target memory in MiB; none keeps the current.
    pub mem_mib: Option<u64>,
    /// The limits the request names.
    pub limits: Option<SandboxLimits>,
    /// The caller's budget; a resize is bounded by the lesser of it and 60 s.
    pub budget: Option<Duration>,
}

/// What a resize answered.
#[derive(Clone, Debug)]
pub struct ResizeOutcome {
    /// The size reached: a shrink the guest cannot complete answers a larger one.
    pub reached: Size,
    /// The sandbox.
    pub sandbox: SandboxView,
}

/// A sandbox as the engine answers it.
#[derive(Clone, Debug)]
pub struct SandboxView {
    entry: Arc<SandboxEntry>,
    unresponsive_since_ms: Option<i64>,
}

impl SandboxView {
    pub(crate) fn new(entry: Arc<SandboxEntry>, unresponsive_since_ms: Option<i64>) -> Self {
        SandboxView {
            entry,
            unresponsive_since_ms,
        }
    }

    /// The row.
    pub fn entry(&self) -> &SandboxEntry {
        &self.entry
    }

    /// The sandbox.
    pub fn sandbox_id(&self) -> SandboxId {
        self.entry.sandbox_id
    }

    /// The node state.
    pub fn state(&self) -> NodeState {
        self.entry.state
    }

    /// Whether a boot of the row launches an application: its template declares one.
    pub fn boots_application(&self) -> bool {
        crate::entry::disk_pause::BootRecord::of(&self.entry.record)
            .ok()
            .flatten()
            .is_some_and(|boot| boot.application.is_some())
    }

    /// The stock key of stock not yet taken; none for any other sandbox.
    pub fn warm_key(&self) -> Option<String> {
        crate::entry::warm::stock_key(&self.entry)
    }

    /// The run's execution.
    pub fn execution_id(&self) -> Option<ExecutionId> {
        self.entry.record.execution_id
    }

    /// The row's execution generation.
    pub fn generation(&self) -> ExecutionGeneration {
        self.entry.record.execution_generation
    }

    /// The size.
    pub fn size(&self) -> Size {
        self.entry.record.size
    }

    /// The VMM, while a VM may exist.
    pub fn backend_id(&self) -> Option<BackendId> {
        self.entry.record.backend_id
    }

    /// The checkpoint the row stands on.
    pub fn checkpoint(&self) -> Option<ArtifactId> {
        self.entry.record.checkpoint().copied()
    }

    /// The running deadline, Unix milliseconds; the largest value while paused.
    pub fn deadline_ms(&self) -> i64 {
        self.entry.record.deadline_ms
    }

    /// Why the run ended.
    pub fn end_reason(&self) -> Option<&str> {
        self.entry.record.end_reason.as_deref()
    }

    /// Since when the agent is reported unresponsive.
    pub fn agent_unresponsive_since_ms(&self) -> Option<i64> {
        self.unresponsive_since_ms
    }
}

/// The running deadline a run that starts now gets.
pub(crate) fn running_deadline<D: Driver + 'static>(
    core: &Core<D>,
    entry_ttl: Option<u64>,
    now_ms: i64,
) -> i64 {
    let ttl = entry_ttl.unwrap_or(core.settings.default_ttl_secs);
    after_secs(now_ms, ttl)
}

/// The deadline of a row with no running deadline.
pub(crate) const NO_DEADLINE: i64 = i64::MAX;

/// Refuses a request that names another run than the row's.
pub(crate) fn check_run(entry: &SandboxEntry, run: Option<ExecutionId>) -> Result<()> {
    match run {
        Some(run) if entry.record.execution_id != Some(run) => StaleRunSnafu {
            sandbox: entry.sandbox_id,
        }
        .fail(),
        _ => Ok(()),
    }
}

/// The live row, or `not_found`.
pub(crate) fn live_row<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Result<Arc<SandboxEntry>> {
    core.row(&sandbox)
        .ok_or_else(|| NotFoundSnafu { sandbox }.build())
}

/// Refuses a command the row's state does not accept.
pub(crate) fn check_accepts<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    command: Command,
) -> Result<()> {
    if !accepts(entry.state, command) {
        return Err(EngineError::conflict(
            entry.sandbox_id,
            entry.state,
            command.as_str(),
        ));
    }
    // A revision of the environment the SDK daemon did not take blocks captures and lifecycle
    // changes until an identical retry of its update repairs it; a kill stays available.
    if let Some(what) = waits_for_environment(command)
        && crate::entry::environment::delivery_incomplete(entry)
    {
        return Err(EngineError::conflict(entry.sandbox_id, entry.state, what));
    }
    // Neither does one that would find the guest between its old application and its new one.
    if let Some(what) = waits_for_restart(command)
        && crate::entry::environment::restarts_unknown(entry, core.now_ms())
    {
        return Err(EngineError::conflict(entry.sandbox_id, entry.state, what));
    }
    Ok(())
}

/// What a command is refused as while nobody knows how a restart of the application ended; none
/// for a command that does not wait for that.
const fn waits_for_restart(command: Command) -> Option<&'static str> {
    match command {
        Command::Pause => Some("pause while an application restart has no outcome"),
        Command::Snapshot => Some("snapshot while an application restart has no outcome"),
        Command::Resize => Some("resize while an application restart has no outcome"),
        Command::Rollback
        | Command::Kill
        | Command::Resume
        | Command::Touch
        | Command::Patch
        | Command::CancelCreate
        | Command::DeleteRow
        | Command::Get => None,
    }
}

/// What a command that waits for a whole environment delivery is refused as; none for a
/// command that does not wait.
const fn waits_for_environment(command: Command) -> Option<&'static str> {
    match command {
        Command::Pause => Some("pause while the environment's delivery is incomplete"),
        Command::Snapshot => Some("snapshot while the environment's delivery is incomplete"),
        Command::Rollback => Some("rollback while the environment's delivery is incomplete"),
        Command::Resize => Some("resize while the environment's delivery is incomplete"),
        Command::Kill
        | Command::Resume
        | Command::Touch
        | Command::Patch
        | Command::CancelCreate
        | Command::DeleteRow
        | Command::Get => None,
    }
}

/// The ended draft of a row: no run, no VMM, no deadline, the next generation so that a VMM of
/// the run that ended is one generation behind.
pub(crate) fn ended_draft(
    entry: &SandboxEntry,
    reason: Option<&str>,
    ended_here: bool,
    now_ms: i64,
) -> Result<agentrun_node_store::RowDraft> {
    let mut draft = entry.to_draft();
    draft.state = NodeState::Ended;
    draft.updated_at_ms = now_ms;
    draft.record.backend_id = None;
    draft.record.execution_id = None;
    draft.record.deadline_ms = NO_DEADLINE;
    draft.record.end_reason = reason.map(str::to_owned);
    draft.record.ended_here = Some(ended_here);
    draft.record.execution_generation = next_generation(entry.record.execution_generation)?;
    Ok(draft)
}

impl<D: Driver + 'static> Engine<D> {
    /// The sandbox's row, ended rows included.
    pub fn get(&self, sandbox: SandboxId) -> Result<SandboxView> {
        self.core.check_alive()?;
        let entry = self
            .core
            .row_any(&sandbox)?
            .ok_or_else(|| NotFoundSnafu { sandbox }.build())?;
        Ok(self.view(entry))
    }

    /// Whether an execution of this node holds the remote process's backings of the run of
    /// `sandbox` at `execution`: the run opened them, or a restart adopted its VMM, and has not
    /// given them back (a start or a restore holds them before its row runs, a handoff's held
    /// VM while its row is paused), or its row runs at that generation.
    pub fn holds_backings(&self, sandbox: SandboxId, execution: u64) -> bool {
        if self
            .core
            .assembly
            .holds_backings(sandbox, ExecutionGeneration(execution))
        {
            return true;
        }
        self.core
            .row_any(&sandbox)
            .ok()
            .flatten()
            .is_some_and(|entry| {
                entry.state == NodeState::Running
                    && entry.record.execution_generation.0 == execution
            })
    }

    /// Whether the run of `sandbox` at `execution` stands on backings of the remote process that
    /// nobody gave back: what its row says alone is no proof, since it runs a moment longer than
    /// its VMM.
    pub fn stands_on_backings(&self, sandbox: SandboxId, execution: u64) -> bool {
        let generation = ExecutionGeneration(execution);
        self.core.assembly.holds_backings(sandbox, generation)
    }

    /// Whether the backings of the run of `sandbox` at `execution` are left over, so that closing
    /// them stops the device of no guest. That takes proof, and "no run holds them" is none: the
    /// runs of a control process that starts again are filled in while it takes inventory. So
    /// nothing is left over before the inventory ended, nor where the row cannot be read, nor
    /// while the row is of that execution and in a state in which a VM may run.
    pub fn is_left_over(&self, sandbox: SandboxId, execution: u64) -> bool {
        if self.core.gate.in_inventory() || self.holds_backings(sandbox, execution) {
            return false;
        }
        match self.core.row_any(&sandbox) {
            Ok(None) => true,
            Ok(Some(entry)) => {
                entry.record.execution_generation.0 != execution || !may_have_vm(entry.state)
            }
            Err(error) => {
                tracing::warn!(%sandbox, execution, %error, "a backing stays: its row cannot be read");
                false
            }
        }
    }

    /// Whether a close of a run's backing failed and is to be asked again.
    pub fn owes_closes(&self) -> bool {
        self.core.assembly.owes_closes()
    }

    /// Asks the remote process again for each close of a run's backing that failed; answers those
    /// closed now.
    pub fn close_owed_backings(&self) -> Vec<(crate::subsystems::BackingKind, SandboxId, u64)> {
        self.core.assembly.close_owed_backings()
    }

    pub(crate) fn view(&self, entry: Arc<SandboxEntry>) -> SandboxView {
        let since = self
            .core
            .probes
            .lock()
            .get(&entry.sandbox_id)
            .and_then(|probe| probe.unresponsive_since_ms);
        SandboxView::new(entry, since)
    }
}

/// Whether a VM of the row's own execution may run while the row is in `state`. A paused row's VM
/// is kept where the row waits for the end of a handoff.
fn may_have_vm(state: NodeState) -> bool {
    match state {
        NodeState::Creating
        | NodeState::Restoring
        | NodeState::Warm
        | NodeState::Running
        | NodeState::Snapshotting
        | NodeState::Forking
        | NodeState::Pausing
        | NodeState::Paused
        | NodeState::Resuming
        | NodeState::RollingBack => true,
        NodeState::Archiving | NodeState::Killing | NodeState::Quarantined | NodeState::Ended => {
            false
        }
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
