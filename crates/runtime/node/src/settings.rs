//! What the engine runs with: its directories, bounds, timers and the capacity it sells.

use std::path::PathBuf;
use std::time::Duration;

use agentrun_domain::SandboxClass;
use agentrun_launch::{
    BackendProfile, Charge, ChargePolicy, HostMemorySettings, MAX_SANDBOXES_LIMIT, Overcommit,
    Overhead, PressureThresholds,
};
use agentrun_node_config::ControlSection;
use agentrun_vmm_driver::{BootLine, KernelFeatures, PageReporting};
use snafu::ResultExt;

use crate::error::{EngineError, LaunchSnafu, Result};

/// How much longer than its hook may run the node waits for a guest's answer. The agent ends a hook
/// that used all of its time (2 s from its `SIGTERM` to its `SIGKILL`, and 2 s for what it still
/// writes) and answers then: a node that gave up with the hook would never learn that it timed out.
pub const HOOK_ANSWER_MARGIN: Duration = Duration::from_secs(10);

/// The sizes a guest of this node may have (`[machine]`): what a create boots, the most its boot
/// may grow to, and what a resize asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeBounds {
    /// The fewest and the most vCPUs.
    pub vcpus: (u32, u32),
    /// The least and the most memory, in MiB.
    pub mem_mib: (u64, u64),
}

impl SizeBounds {
    /// Every size: a managed node runs what its cell admitted.
    pub const ANY: SizeBounds = SizeBounds {
        vcpus: (1, u32::MAX),
        mem_mib: (1, u64::MAX),
    };

    /// Refuses `vcpus` and `mem_mib` of `what` outside the bounds.
    pub fn check(&self, what: &str, vcpus: u32, mem_mib: u64) -> Result<()> {
        let (fewest, most) = self.vcpus;
        if !(fewest..=most).contains(&vcpus) {
            return Err(EngineError::invalid(format!(
                "{what} has {vcpus} vCPUs: this node runs {fewest} to {most}"
            )));
        }
        let (least, most) = self.mem_mib;
        if !(least..=most).contains(&mem_mib) {
            return Err(EngineError::invalid(format!(
                "{what} has {mem_mib} MiB of memory: this node runs {least} to {most}"
            )));
        }
        Ok(())
    }
}

/// Where the host's memory is under pressure (`capacity.memory`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryPressureSettings {
    /// The used share above which pressure is elevated, in millionths.
    pub elevated_used_ppm: u64,
    /// The stall above which it is, in hundredths of a percent.
    pub elevated_stall_centipercent: u32,
    /// The used share above which it is high, in millionths.
    pub high_used_ppm: u64,
}

impl Default for MemoryPressureSettings {
    fn default() -> Self {
        let thresholds = PressureThresholds::default();
        MemoryPressureSettings {
            elevated_used_ppm: thresholds.memory_elevated_used_ppm,
            elevated_stall_centipercent: thresholds.memory_elevated_stall_centipercent,
            high_used_ppm: thresholds.memory_high_used_ppm,
        }
    }
}

/// The places of each lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneBounds {
    /// Reads: gets, queries, metrics.
    pub reads: usize,
    /// What ends a run: kill, delete, cancel, fence.
    pub ends: usize,
    /// Mutations that wait for the host alone: touch, patch, resize, network policy.
    pub mutations: usize,
    /// Pauses, snapshots, fork sources and the pauses of moves: each waits for its guest's hook.
    pub captures: usize,
    /// Everything that starts a guest.
    pub starts: usize,
    /// Work after an answer.
    pub background: usize,
    /// Takes of disk versions: each waits for its guest.
    pub versions: usize,
}

impl LaneBounds {
    /// The places of each lane `node`'s `[node.lanes]` gives on a host of `cpus` CPUs: the one
    /// resolver of the lanes, which the engine and the spawn block's size both read.
    pub fn of(node: &agentrun_node_config::NodeSettings, cpus: u32) -> Self {
        LaneBounds {
            reads: count(node.lanes.reads),
            ends: count(node.lanes.ends),
            mutations: count(node.lanes.mutations),
            captures: count(node.lanes.captures),
            starts: count(node.starts_lane(cpus)),
            background: count(node.lanes.background),
            versions: count(node.lanes.versions),
        }
    }

    /// The places of every lane together.
    pub fn total(&self) -> usize {
        self.reads
            + self.ends
            + self.mutations
            + self.captures
            + self.starts
            + self.background
            + self.versions
    }
}

impl Default for LaneBounds {
    fn default() -> Self {
        LaneBounds {
            reads: 16,
            ends: 32,
            mutations: 64,
            captures: 64,
            starts: 32,
            background: 8,
            versions: 64,
        }
    }
}

/// The rounds that protect running sandboxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplicaRounds {
    /// Rounds at once: each writes its guest's memory, and holds its place until that is encoded.
    pub at_once: usize,
    /// Thousandths of one CPU over one period below which a guest takes no round.
    pub busy_cpu_permille: u64,
    /// How long after it was due a round waits at most while starts run.
    pub start_deferral: Duration,
}

impl Default for ReplicaRounds {
    fn default() -> Self {
        ReplicaRounds {
            at_once: 2,
            busy_cpu_permille: 10,
            start_deferral: Duration::from_secs(30),
        }
    }
}

impl ReplicaRounds {
    /// The rounds of a node's `[replica]` section. A node that names none runs its rounds by the
    /// design's values: a start that asks for protection never goes without it unsaid.
    pub fn of(section: &agentrun_node_config::ReplicaSettings) -> Self {
        let design = ReplicaRounds::default();
        ReplicaRounds {
            at_once: section.rounds_at_once.map_or(design.at_once, |rounds| {
                usize::try_from(rounds).unwrap_or(usize::MAX).max(1)
            }),
            busy_cpu_permille: section
                .busy_cpu_permille
                .map_or(design.busy_cpu_permille, u64::from),
            start_deferral: section
                .start_deferral_secs
                .map_or(design.start_deferral, Duration::from_secs),
        }
    }
}

/// The engine's settings. [`EngineSettings::new`] gives the defaults for a system directory;
/// [`EngineSettings::from_control`] reads the node file.
#[derive(Clone, Debug)]
pub struct EngineSettings {
    /// `node.system_dir`: the node store, `owner.key`, `vms/`.
    pub system_dir: PathBuf,
    /// `node.run_dir`: `unrecorded-kills/` and other small files a host reset clears.
    pub run_dir: PathBuf,
    /// The first data directory: `snapshots/` holds the checkpoints.
    pub data_dir: PathBuf,
    /// Where the remote process keeps its named-peer imports (`attempts/<attempt>/`); none on a
    /// node that imports nothing from a peer.
    pub peer_imports: Option<PathBuf>,
    /// The remote process's hydration stores: where it holds objects of chains whole, each
    /// named as the publication store names it. A build reads a chain's objects there too.
    pub hydration_dirs: Vec<PathBuf>,
    /// `hydration.automatic`: whether each running guest's chains are filled.
    pub hydration_automatic: bool,
    /// `hydration.max_fills`: the fills of memory chains that run at once, and as many others.
    pub hydration_max_fills: usize,
    /// `hydration.disk_delay_secs`: how long a running guest's disk waits before its fill.
    pub hydration_disk_delay: Duration,
    /// `hydration.max_bytes`: what the hydration store may hold beyond the objects running
    /// guests read; 0 is a quarter of its filesystems, at most 1 TiB.
    pub hydration_max_bytes: u64,
    /// The most bytes one hot fill warms of a memory chain's plan
    /// (`hydration.hot_memory_cap_bytes`).
    pub hydration_hot_memory_cap_bytes: u64,
    /// The most bytes one hot fill warms of a disk chain's read record
    /// (`hydration.hot_disk_cap_bytes`).
    pub hydration_hot_disk_cap_bytes: u64,
    /// The most bytes one hot fill warms of an overlay image's recorded first reads
    /// (`hydration.hot_image_cap_bytes`).
    pub hydration_hot_image_cap_bytes: u64,
    /// The bytes the hot entries may hold in the sparse cache (`hydration.hot_budget_bytes`).
    pub hydration_hot_budget_bytes: u64,
    /// How long a hot entry stays while nothing of its template starts
    /// (`hydration.hot_idle_days`).
    pub hydration_hot_idle: Duration,
    /// `node.managed`.
    pub managed: bool,
    /// `node.max_sandboxes`.
    pub max_sandboxes: u64,
    /// `node.max_concurrent_restores`: the restore gate's bound.
    pub max_concurrent_restores: u64,
    /// The lanes' places.
    pub lanes: LaneBounds,
    /// `lifecycle.terminal_retention_secs`.
    pub terminal_retention: Duration,
    /// `capacity.disk.usage_refresh_secs`: how often the node's filesystems are measured.
    pub disk_measure_period: Duration,
    /// `lifecycle.sweep_interval_secs`.
    pub sweep_interval: Duration,
    /// `lifecycle.agent_probe_period_secs`.
    pub agent_probe_period: Duration,
    /// The bound of one probe of an agent.
    pub agent_probe_check_bound: Duration,
    /// `vmm.cloud_hv.guest_boot_timeout_secs`: how long a firmware guest's boot may take until
    /// its agent answers; none on a node whose guests boot its kernel.
    pub guest_boot_timeout: Option<Duration>,
    /// `lifecycle.guest_answer_timeout_secs`: how long the first answer of a guest on the node's
    /// kernel may take after its boot or its restore.
    pub guest_answer_timeout: Duration,
    /// Missed probes in a row after which an agent is reported unresponsive.
    pub agent_probe_misses: u32,
    /// `lifecycle.orphan_age_guard_secs`: unclaimed files younger than this stay.
    pub orphan_age_guard: Duration,
    /// `lifecycle.expire_ttl`: a standalone create that names no TTL runs this long.
    pub default_ttl_secs: u64,
    /// `lifecycle.idle_pause_ttl`: a standalone sandbox that names no idle timeout pauses after
    /// this long with no data-plane session.
    pub default_idle_secs: u64,
    /// `lifecycle.max_create_budget_secs`.
    pub max_create_budget: Duration,
    /// `lifecycle.create_operation_lifetime_secs`.
    pub create_operation_lifetime: Duration,
    /// `recovery.settle_deadline_secs`: the settling phase ends at the latest after this long.
    pub settle_deadline: Duration,
    /// Guests the settling phase asks at once.
    pub settle_concurrency: usize,
    /// `node.progress_stall_secs`: a start step, a settling check or the backing keeper that has
    /// not moved for this long fails `/livez` and the watchdog.
    pub progress_stall: Duration,
    /// `node.slow_start_ms`: a start that took this long is told in the log with its stages.
    pub slow_start: Duration,
    /// How long a resume waits for the release of its previous VMM's launch.
    pub resume_release_wait: Duration,
    /// Attempts of a seal's preparation.
    pub seal_attempts: u32,
    /// The gap between two attempts of a seal's preparation.
    pub seal_retry_gap: Duration,
    /// The pauses that the node makes by itself at once.
    pub own_pauses_at_once: usize,
    /// The longest an own pause waits for the guest's hook.
    pub own_pause_hook_wait: Duration,
    /// The first wait before an own pause that left its VM running is tried again.
    pub own_pause_retry_first: Duration,
    /// The longest wait between two tries of an own pause.
    pub own_pause_retry_max: Duration,
    /// How long past its deadline a sandbox whose expiry pauses it may refuse the pause (a
    /// process holds a mount that the pause leaves out): it is ended then.
    pub expiry_pause_grace: Duration,
    /// Threads that release launches after their VMM exits.
    pub launch_release_workers: usize,
    /// The bound of a resize.
    pub resize_bound: Duration,
    /// How long after its `SIGKILL` a killed VMM's exit may come before it is logged: a kill
    /// waits for no exit, and ends the run logically while the VMM's exit releases its handle.
    pub kill_exit_bound: Duration,
    /// The bound of a capture's hook where the request names none.
    pub hook_bound: Duration,
    /// `reclaim.steps`: the guest's shed of memory before a pause that keeps memory.
    pub reclaim_steps: Vec<agentrun_guest_wire::operations::ReclaimStep>,
    /// `reclaim.step_budget_ms`: each step of the guest's shed of memory before a capture.
    pub reclaim_step_budget: Duration,
    /// `mounts.workload_hold_budget_ms`: how long a pause may take to stop the workload and write
    /// back its live mounts, where the sandbox names no budget of its own.
    pub workload_hold_budget: Duration,
    /// `mounts.workload_hold_budget_max_ms`: the most a sandbox may name.
    pub workload_hold_budget_max: Duration,
    /// The bound of an `after_restore` hook.
    pub after_restore_bound: Duration,
    /// The longest wait between two discoveries that failed retryably.
    pub discovery_retry_max: Duration,
    /// The ceiling of each resource the node sells.
    pub ceiling: Charge,
    /// The one function that charges a sandbox.
    pub charge_policy: ChargePolicy,
    /// Host memory admission.
    pub host_memory: HostMemorySettings,
    /// The backend's per-VM host objects the launch ledger counts.
    pub launch_profile: BackendProfile,
    /// The largest guest whose mappings fit the host's map count, in MiB.
    pub mapping_bound_mib: u64,
    /// How the order of the free blocks that a guest reports is picked.
    pub page_reporting: PageReporting,
    /// `machine.trim_free_lists_secs`: how often a guest gives back what its CPUs' free lists
    /// hold; 0 is never.
    pub trim_free_lists_secs: u32,
    /// `warm.max_fraction`: idle and building stock's share of the vCPUs and memory the node
    /// sells.
    pub warm_max_fraction: f64,
    /// `warm.probe_period_secs`: how often each idle running guest of stock is probed.
    pub warm_probe_period: Duration,
    /// The bound of one probe of a guest of stock.
    pub warm_probe_bound: Duration,
    /// The bound of a take's owed `after_restore` hook of running stock.
    pub take_hook_bound: Duration,
    /// `publication.concurrent_jobs`: publication jobs that run at once.
    pub publication_jobs: usize,
    /// The replica rounds.
    pub replicas: ReplicaRounds,
    /// `publication.retry_after_secs`: the wait, jittered, before a failed step is tried again.
    pub publication_retry_after: Duration,
    /// `publication.reprobe_after_secs`: how often a job blocked for an operator is asked
    /// again.
    pub publication_reprobe_after: Duration,
    /// How many templates the node pulls at once from one origin.
    pub template_pulls: usize,
    /// The node's durable origin: a pull from another origin is infeasible here. None checks
    /// nothing: the remote process reads from the one origin it is configured with.
    pub durable_origin: Option<String>,
    /// `network.native.marks`: the admission marks' `(prefix, mask)`.
    pub native_marks: (u32, u32),
    /// `admission.max_network_slots` on a node with native networking, else 0: the launch
    /// ledger's bound of starts that take a network slot.
    pub max_network_slots: u64,
    /// `lifecycle.publication_deadline_secs`: an archive attempt's `commit_not_after`.
    pub publication_deadline: Duration,
    /// `lifecycle.kept_copy_max_age_secs`: how long a committed archive's checkpoint is kept.
    pub kept_copy_max_age: Duration,
    /// The first wait of an archive call a transport error failed.
    pub archive_retry_first: Duration,
    /// The longest wait of an archive call.
    pub archive_retry_max: Duration,
    /// The most children a standalone fork restores.
    pub fork_max: u32,
    /// The guest kit a node-configured template's VM is built from; none refuses a template
    /// registration.
    pub guest: Option<crate::entry::GuestKit>,
    /// Whether the node file gives the node a network process, which serves its data plane: a
    /// start with the SDK daemon needs one, up or not.
    pub has_data_plane: bool,
    /// The guest base a registered template's VM is built from, with the tools its version
    /// pins; none refuses a start of a registered template the node does not hold.
    pub guest_base: Option<crate::entry::GuestBase>,
    /// Whether a template's overlay images are attached as pmem devices the guest mounts with
    /// DAX (`remote_block.lower_dax` as the node decided it at start), rather than as read-only
    /// drives. Every template the node lays out holds each of its images decoded.
    pub lower_dax: bool,
    /// Whether the VMM maps a served device as pmem (Firecracker with its pmem device proof):
    /// a restore maps a pmem image the node does not hold decoded from the remote process's
    /// device of it, and a start over a template the node does not hold need not wait for its
    /// pull.
    pub served_pmem_images: bool,
    /// Whether a boot of a template that the node holds whole stands on the device that serves its
    /// disk's chain all the same (`remote_block.serve_held_images`).
    pub serve_held_images: bool,
    /// The directories that hold the objects of the templates that the node file declares, which
    /// the remote process reads too.
    pub template_dirs: Vec<PathBuf>,
    /// `[classes]`: each class's reclaim age, which a cold boot's line carries and a restored
    /// best-effort guest's hello.
    pub classes: agentrun_node_config::ClassesSettings,
    /// The most flows open at once that a create may ask for where its class names no ceiling:
    /// never more than one sandbox can get of an egress worker. On a managed node that alone
    /// bounds it, since the control plane holds the classes' ceilings.
    pub open_flows_max: u32,
    /// The artifact root (`artifact_storage.root`): toolkit images live under it; none keeps
    /// them under the data directory.
    pub artifact_root: Option<PathBuf>,
    /// The diagnostics store and its drain.
    pub diagnostics: DiagnosticsSettings,
    /// How a publication stores a memory image's generation.
    pub memory_object_compression: agentrun_publication::Compression,
    /// The steps of a startup build between its ready guest and its capture.
    pub startup_build: crate::entry::StartupBuildSettings,
    /// The persistent root-disk checkpoints: their backlog's bounds, the maintenance loop's
    /// period and how their layers are stored.
    pub rootfs: crate::entry::RootfsSettings,
    /// The sizes a guest may have.
    pub sizes: SizeBounds,
    /// Where the host's memory is under pressure.
    pub memory_pressure: MemoryPressureSettings,
    /// `capacity.disk.evict_above` and `evict_to`: the disk guard's watermarks.
    pub disk_watermarks: crate::flat::DiskWatermarks,
    /// `capacity.disk.high_above` and `refuse_above`, in millionths: above the first the disk's
    /// pressure is high, above the second critical, and what adds bytes is refused `disk_full`.
    pub disk_pressure_ppm: (u64, u64),
    /// Every data directory (`node.data_dirs`, else the system directory): the filesystems the
    /// disk's reading sums.
    pub data_dirs: Vec<PathBuf>,
    /// The remote process's sparse chunk cache (`remote_block.sparse_cache_dir`, else
    /// `remote_memory.sparse_cache_dir`, else `<system_dir>/sparse-chunks`), whose entries no
    /// reader holds the disk guard evicts under pressure; none on a node that keeps no cache.
    pub sparse_cache_dir: Option<PathBuf>,
    /// `remote_block.sparse_cache_max_bytes`: what the sparse chunk cache may hold beside the hot
    /// entries; 0 is a tenth of its filesystem, at most 32 GiB.
    pub sparse_cache_max_bytes: u64,
}

/// The diagnostics store and its drain: what the store keeps, how often the guests that asked
/// are drained, by how many threads, and the recording a create that names none of its own runs.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsSettings {
    /// What the store keeps.
    pub limits: agentrun_node_store::DiagnosticsLimits,
    /// How often each guest that asked is drained.
    pub drain_period: Duration,
    /// The threads that drain.
    pub drain_threads: usize,
    /// The guest's sampling period, in seconds.
    pub period_secs: u32,
    /// The processes each list of a sample names.
    pub top_n: u32,
    /// The guest's watermark, in percent.
    pub watermark_percent: u32,
}

impl Default for DiagnosticsSettings {
    fn default() -> Self {
        DiagnosticsSettings {
            limits: agentrun_node_store::DiagnosticsLimits::default(),
            drain_period: Duration::from_secs(30),
            drain_threads: 4,
            period_secs: 5,
            top_n: 10,
            watermark_percent: 75,
        }
    }
}

impl EngineSettings {
    /// The defaults for a node whose system, run and data directories are given, selling
    /// `ceiling`.
    pub fn new(
        system_dir: impl Into<PathBuf>,
        run_dir: impl Into<PathBuf>,
        data_dir: impl Into<PathBuf>,
        ceiling: Charge,
    ) -> Self {
        EngineSettings {
            system_dir: system_dir.into(),
            run_dir: run_dir.into(),
            data_dir: data_dir.into(),
            peer_imports: None,
            hydration_dirs: Vec::new(),
            hydration_automatic: true,
            hydration_max_fills: 8,
            hydration_disk_delay: Duration::from_secs(30),
            hydration_max_bytes: 0,
            hydration_hot_memory_cap_bytes: 128 << 20,
            hydration_hot_disk_cap_bytes: 128 << 20,
            hydration_hot_image_cap_bytes: 256 << 20,
            hydration_hot_budget_bytes: 10 << 30,
            hydration_hot_idle: Duration::from_secs(10 * 24 * 60 * 60),
            managed: false,
            max_sandboxes: 4_096,
            max_concurrent_restores: 1_024,
            lanes: LaneBounds::default(),
            terminal_retention: Duration::from_secs(86_400),
            disk_measure_period: Duration::from_secs(5),
            sweep_interval: Duration::from_secs(10),
            agent_probe_period: Duration::from_secs(60),
            agent_probe_check_bound: Duration::from_millis(5_000),
            guest_boot_timeout: None,
            guest_answer_timeout: Duration::from_secs(30),
            agent_probe_misses: 3,
            orphan_age_guard: Duration::from_secs(600),
            default_ttl_secs: 86_400,
            default_idle_secs: 30 * 60,
            max_create_budget: Duration::from_secs(3_600),
            create_operation_lifetime: Duration::from_secs(3_600),
            settle_deadline: Duration::from_secs(30),
            settle_concurrency: 16,
            progress_stall: Duration::from_secs(300),
            slow_start: Duration::from_secs(1),
            resume_release_wait: Duration::from_millis(5_000),
            seal_attempts: 3,
            seal_retry_gap: Duration::from_millis(200),
            own_pauses_at_once: 4,
            own_pause_hook_wait: Duration::from_millis(30_000),
            own_pause_retry_first: Duration::from_secs(10),
            own_pause_retry_max: Duration::from_secs(300),
            expiry_pause_grace: Duration::from_secs(600),
            launch_release_workers: 32,
            resize_bound: Duration::from_secs(60),
            kill_exit_bound: Duration::from_secs(2),
            hook_bound: Duration::from_secs(600),
            reclaim_steps: vec![agentrun_guest_wire::operations::ReclaimStep::Sync],
            reclaim_step_budget: Duration::from_millis(500),
            workload_hold_budget: Duration::from_secs(10),
            workload_hold_budget_max: Duration::from_secs(60),
            after_restore_bound: Duration::from_secs(60),
            discovery_retry_max: Duration::from_secs(30),
            ceiling,
            charge_policy: ChargePolicy::new(Overhead::default(), Overcommit::ONE, Overcommit::ONE),
            host_memory: HostMemorySettings::default(),
            launch_profile: BackendProfile {
                sockets_per_vm: 2,
                descriptors_per_vm: 8,
                ..BackendProfile::default()
            },
            mapping_bound_mib: u64::MAX,
            page_reporting: PageReporting::default(),
            trim_free_lists_secs: 10,
            warm_max_fraction: 0.25,
            warm_probe_period: Duration::from_secs(30),
            warm_probe_bound: Duration::from_secs(5),
            take_hook_bound: Duration::from_secs(60),
            publication_jobs: 4,
            replicas: ReplicaRounds::default(),
            publication_retry_after: Duration::from_secs(15),
            publication_reprobe_after: Duration::from_secs(300),
            template_pulls: 8,
            durable_origin: None,
            native_marks: (0x8000_0000, 0x8000_0000),
            max_network_slots: 0,
            publication_deadline: Duration::from_secs(1_800),
            kept_copy_max_age: Duration::from_secs(300),
            archive_retry_first: Duration::from_secs(2),
            archive_retry_max: Duration::from_secs(300),
            fork_max: 16,
            guest: None,
            has_data_plane: true,
            guest_base: None,
            lower_dax: false,
            served_pmem_images: false,
            serve_held_images: false,
            template_dirs: Vec::new(),
            classes: agentrun_node_config::ClassesSettings::default(),
            open_flows_max: agentrun_domain::OPEN_FLOWS_CEILING,
            artifact_root: None,
            diagnostics: DiagnosticsSettings::default(),
            memory_object_compression: agentrun_publication::Compression::MEMORY_DEFAULT,
            startup_build: crate::entry::StartupBuildSettings::default(),
            rootfs: crate::entry::RootfsSettings::default(),
            sizes: SizeBounds::ANY,
            memory_pressure: MemoryPressureSettings::default(),
            disk_watermarks: crate::flat::DiskWatermarks::default(),
            disk_pressure_ppm: (900_000, 950_000),
            data_dirs: Vec::new(),
            sparse_cache_dir: None,
            sparse_cache_max_bytes: 0,
        }
    }

    /// The settings the node file gives the control process on a host of `cpus` CPUs, selling
    /// `ceiling` (derived from the host at start).
    pub fn from_control(control: &ControlSection<'_>, cpus: u32, ceiling: Charge) -> Result<Self> {
        let node = control.node;
        let data_dir = node
            .data_dirs()
            .into_iter()
            .next()
            .unwrap_or_else(|| node.system_dir.clone());
        let mut settings = EngineSettings::new(&node.system_dir, &node.run_dir, data_dir, ceiling);
        let lifecycle = control.lifecycle;
        let capacity = control.capacity;
        settings.managed = node.managed;
        settings.max_sandboxes = node.max_sandboxes.min(MAX_SANDBOXES_LIMIT);
        settings.max_concurrent_restores = node.max_concurrent_restores.max(1);
        if let Some(order) = control.machine.page_reporting_order {
            settings.page_reporting = PageReporting::Fixed(order);
        }
        settings.trim_free_lists_secs = control.machine.trim_free_lists_secs;
        settings.progress_stall = Duration::from_secs(node.progress_stall_secs);
        settings.slow_start = Duration::from_millis(node.slow_start_ms);
        if control.network.native.enabled {
            settings.max_network_slots = control.admission.max_network_slots;
        }
        if let Some(marks) = control.network.native.mark_range() {
            settings.native_marks = marks;
        }
        settings.lanes = LaneBounds::of(node, cpus);
        settings.terminal_retention = Duration::from_secs(lifecycle.terminal_retention_secs);
        settings.sweep_interval = Duration::from_secs(lifecycle.sweep_interval_secs);
        settings.agent_probe_period = Duration::from_secs(lifecycle.agent_probe_period_secs);
        settings.guest_boot_timeout = control.vmm.cloud_hv.guest_boot_timeout();
        settings.orphan_age_guard = Duration::from_secs(lifecycle.orphan_age_guard_secs);
        settings.default_ttl_secs = lifecycle.expire_ttl.secs();
        settings.default_idle_secs = lifecycle.idle_pause_ttl.secs();
        settings.max_create_budget = Duration::from_secs(lifecycle.max_create_budget_secs);
        settings.guest_answer_timeout = Duration::from_secs(lifecycle.guest_answer_timeout_secs);
        settings.create_operation_lifetime =
            Duration::from_secs(lifecycle.create_operation_lifetime_secs);
        settings.publication_deadline = Duration::from_secs(lifecycle.publication_deadline_secs);
        settings.kept_copy_max_age = Duration::from_secs(lifecycle.kept_copy_max_age_secs);
        settings.reclaim_steps = crate::entry::shed_steps("reclaim.steps", &control.reclaim.steps)?;
        settings.reclaim_step_budget = Duration::from_millis(control.reclaim.step_budget_ms.max(1));
        settings.workload_hold_budget =
            Duration::from_millis(u64::from(control.mounts.workload_hold_budget_ms));
        settings.workload_hold_budget_max =
            Duration::from_millis(u64::from(control.mounts.workload_hold_budget_max_ms));
        settings.classes = *control.classes;
        let reach = control.network.native.workers.flows_in_reach();
        settings.open_flows_max = match node.managed {
            true => reach,
            false => reach.min(agentrun_domain::OPEN_FLOWS_CEILING),
        };
        if !node.managed {
            let machine = control.machine;
            settings.sizes = SizeBounds {
                vcpus: (machine.min_vcpus, machine.max_vcpus),
                mem_mib: (machine.min_mem_mib, machine.max_mem_mib),
            };
        }
        settings.memory_pressure = MemoryPressureSettings {
            elevated_used_ppm: ppm(capacity.memory.elevated_used_ratio),
            // A percentage of at most 100 with two decimals: the cast loses nothing else.
            elevated_stall_centipercent: (capacity.memory.elevated_stall_percent.clamp(0.0, 100.0)
                * 100.0)
                .round() as u32,
            high_used_ppm: ppm(capacity.memory.high_used_ratio),
        };
        settings.disk_watermarks = crate::flat::DiskWatermarks {
            evict_above_ppm: ppm(capacity.disk.evict_above),
            evict_to_ppm: ppm(capacity.disk.evict_to),
        };
        settings.disk_measure_period = Duration::from_secs(capacity.disk.usage_refresh_secs.max(1));
        settings.disk_pressure_ppm = (
            ppm(capacity.disk.high_above),
            ppm(capacity.disk.refuse_above),
        );
        settings.data_dirs = node.data_dirs();
        settings.startup_build =
            crate::entry::StartupBuildSettings::from_config(control.template, control.reclaim)?;
        let overhead = Overhead {
            memory_base_mib: capacity.overhead.memory_base_mib,
            memory_per_guest_gib_mib: capacity.overhead.memory_per_guest_gib_mib,
            memory_per_vcpu_mib: capacity.overhead.memory_per_vcpu_mib,
            memory_remote_mib: capacity.overhead.memory_remote_mib,
            cpu_millicores: capacity.overhead.cpu_millicores,
        };
        let cpu = Overcommit::from_factor(capacity.cpu.overcommit, Overcommit::CPU_MAX)
            .context(LaunchSnafu)?;
        let memory = Overcommit::from_factor(capacity.memory.overcommit, Overcommit::MEMORY_MAX)
            .context(LaunchSnafu)?;
        settings.charge_policy = ChargePolicy::new(overhead, cpu, memory);
        settings.warm_max_fraction = control.warm.max_fraction;
        settings.warm_probe_period = Duration::from_secs(control.warm.probe_period_secs.max(1));
        settings.publication_jobs = count(control.publication.concurrent_jobs);
        settings.replicas = ReplicaRounds::of(control.replica);
        settings.publication_retry_after =
            Duration::from_secs(control.publication.retry_after_secs.max(1));
        settings.memory_object_compression = control.snapshot.memory_object_compression;
        settings.rootfs = crate::entry::RootfsSettings::from_config(
            control.remote_block,
            control.snapshot.disk_object_compression,
        );
        let diagnostics = control.diagnostics;
        let reserve_cap = match capacity.disk.node_reserve_mib {
            0 => u64::MAX,
            reserve => reserve / 4,
        };
        let small = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
        settings.diagnostics = DiagnosticsSettings {
            limits: agentrun_node_store::DiagnosticsLimits {
                keep_samples: small(diagnostics.keep_samples).max(1),
                keep_events: small(diagnostics.keep_events).max(1),
                keep_sentries: 64,
                retention: Duration::from_secs(diagnostics.retention_hours.saturating_mul(3_600)),
                max_bytes: diagnostics.max_mib.min(reserve_cap).saturating_mul(1 << 20),
            },
            drain_period: Duration::from_secs(diagnostics.drain_period_secs.max(1)),
            drain_threads: usize::try_from(diagnostics.drain_threads.max(1)).unwrap_or(1),
            period_secs: small(diagnostics.period_secs).max(1),
            top_n: small(diagnostics.top_n).max(1),
            watermark_percent: small(diagnostics.watermark_percent).min(100),
        };
        settings.host_memory = HostMemorySettings {
            min_available_mib: capacity.memory.min_available_mib.max(1),
            start_reserve_mib: capacity.memory.start_reserve_mib.max(1),
        };
        Ok(settings)
    }

    /// The directory of the checkpoints of the first data directory.
    pub fn snapshots_dir(&self) -> PathBuf {
        self.data_dir.join("snapshots")
    }

    /// The shards' data directories: `data_dir` first, then each other in order, once each.
    pub fn shard_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.data_dir.clone()];
        for dir in &self.data_dirs {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs
    }

    /// The directory of the toolkit images: `toolkits/` under the artifact root.
    pub fn toolkits_dir(&self) -> PathBuf {
        self.artifact_root
            .as_ref()
            .unwrap_or(&self.data_dir)
            .join("toolkits")
    }

    /// The directory of the kills the store could not record.
    pub fn unrecorded_kills_dir(&self) -> PathBuf {
        self.run_dir.join("unrecorded-kills")
    }

    /// The profile of the node's guests; a node that names no guest of its own runs Linux ones.
    pub fn guest_profile(&self) -> &'static agentrun_artifact_format::GuestProfile {
        (self.guest_base.as_ref()).map_or(&agentrun_artifact_format::profile::LINUX, |base| {
            base.runtime.profile()
        })
    }

    /// The port at which its guests' agents answer the node: one of the node's own, whose places no
    /// client can take. A guest whose agent is a service takes its binding there alone.
    pub(crate) fn agent_port(&self) -> u32 {
        match self.guest_profile().bootstrap.is_service() {
            true => agentrun_guest_wire::transport::AGENT_PORT,
            false => agentrun_guest_wire::transport::MANAGEMENT_PORT,
        }
    }

    /// Whether the node's guests run Android, whose boot goes on after its agent answers.
    pub(crate) fn boots_android(&self) -> bool {
        self.guest_profile().bootstrap == agentrun_artifact_format::Bootstrap::AndroidInit
    }

    /// How long a create of the node's own API waits where its caller does not say: a minute, and
    /// what the boot of a firmware guest may take before, or that of Android after.
    pub fn create_wait(&self) -> Duration {
        let boot = match self.boots_android() {
            true => crate::android_guest::ANDROID_BOOT,
            false => self.guest_boot_timeout.unwrap_or_default(),
        };
        (Duration::from_secs(60) + boot).min(self.max_create_budget)
    }

    /// What a cold boot of a sandbox of `class` takes on its line after the layout's words: the
    /// class's reclaim age, the node's rule for the blocks a guest reports and the node's kernel
    /// features (none kept where the node has no guest base). The guest link is the network plane's, which the engine adds.
    pub fn boot_line(&self, class: SandboxClass) -> BootLine {
        let kernel_features = match (&self.guest_base, &self.guest) {
            (Some(base), _) => base.kernel_features,
            (None, Some(kit)) => kit.kernel_features,
            (None, None) => KernelFeatures::default(),
        };
        BootLine {
            reclaim_min_age_ms: self.classes.of(class).reclaim_min_age_ms,
            kernel_features,
            page_reporting: self.page_reporting,
            network: None,
        }
    }

    /// The reclaim age that the hello of a restore says to a guest of `class`: its class's. The
    /// guest's memory holds the age of the guest that was captured, which may have been of
    /// another class or on a node of another age.
    pub fn restored_reclaim_age(&self, class: SandboxClass) -> u64 {
        self.classes.of(class).reclaim_min_age_ms
    }
}

/// A share of a filesystem in millionths; the node file's check keeps it in (0, 1].
fn ppm(share: f64) -> u64 {
    // The clamp keeps the value in [0, 1e6]: the cast loses nothing.
    (share.clamp(0.0, 1.0) * 1_000_000.0).round() as u64
}

fn count(places: u32) -> usize {
    usize::try_from(places.max(1)).unwrap_or(usize::MAX)
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
