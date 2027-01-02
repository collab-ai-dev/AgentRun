//! The control process: its start order ([`START_ORDER`]), its composition over the backend the
//! node file names ([`Backend`]), its readiness and watchdog, and its stop.
//!
//! The control process starts, supervises and ends no other node process: the remote and
//! network processes are units of their own, and the egress workers are transient units of the
//! worker supervisor ([`crate::egress::WorkerLauncher`]).

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_agent_link::LinkConfig;
use agentrun_capability::{
    CAPABILITY_ENABLED, HostCapabilities, HostCapability, HostProber, Prober, Process,
};
use agentrun_error::BoxError;
use agentrun_identity::{InstanceId, NodeId, Uuid};
use agentrun_launch::{
    Charge, ComponentRequests, GuestVolume, Overcommit, PPM, Sellable, SellableSettings,
};
use agentrun_metrics::{ExportSettings, Exporter, PeriodicExport, Registry};
use agentrun_node::egress::EgressSupervisor;
use agentrun_node::subsystems::{
    ArchiveAuthority, GuestAgent, LinkedGuest, LocalAssembly, LocalSettings, MemoryOpen, NetPlane,
    NoLink, PublishedReader, RemoteBackings, RemoteChannel, RemoteHealth, RemotePublication,
    RoundEncoder, StartAssembly,
};
use agentrun_node::{Background, Engine, EngineParts, EngineSettings, LaneBounds, NodeIdentity};
use agentrun_node_api::{
    Credentials, NetworkReach, NodeApi, NodeApiSettings, PlacementBounds, PublishedResolver,
};
use agentrun_node_config::{
    Listen, MemoryProtection, NodeConfiguration, PlacementSettings, TokenSource, Transport,
};
use agentrun_node_store::{NodeStore, RowObserver, StoreConfig, StoreIdentity};
use agentrun_ticket::{IssuerKey, KeyId, TicketIssuer};
use agentrun_tls::{HopIdentity, HopListener, IdentityFiles, ListenerMode, ListenerSettings};
use agentrun_vmm_driver::PageReporting;
use agentrun_vmm_driver::cpu_template::{CatalogFile, CpuTemplateCatalog};
use agentrun_vmm_driver::mappings::mapping_bound_mib;
use snafu::IntoError as _;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::audit_files::AuditFiles;
use crate::backend::{
    Backend, BackendInputs, BackendKind, HostFacts, decided_capabilities, probe_context,
    prove_at_start, vmm_namespace,
};
use crate::cell::{AttemptNames, CellArchives, CellClient};
use crate::egress::versions::Versions;
use crate::error::{DaemonError, Result, boxed};
use crate::start::{Progress, Step, not_composed, step};
use crate::systemd::{Manager, Notice};
use crate::topology::SlotTopology;

/// The control process's start order.
pub const START_ORDER: &[Step] = &[
    step("load the configuration"),
    step("validate the configuration"),
    step("raise the open-descriptor limit"),
    step("take the listeners systemd kept"),
    step("start the progress marks and the watchdog feed"),
    step("derive what the node sells and check the units' memory protection"),
    step("create the directories and open the node store"),
    not_composed("read the routes the native network journal holds"),
    step("probe the host capabilities"),
    step("read the credentials, resolve the instance, load the owner lease key"),
    step("claim the node's marks and install the native policy table"),
    step("prepare the VMM driver"),
    not_composed("attach the network feed to the store; open the native admissions"),
    not_composed("load the range identity, claim the hydration directory"),
    step("build the engine and the mount plane"),
    not_composed("build the ticket signer and the tenant state"),
    step("prepare the first egress worker group"),
    step("bind the control listener and send READY=1"),
    step("serve"),
    step("take inventory"),
    not_composed("close native admissions no surviving sandbox owns"),
    step("start the link to the network process"),
    step("reconcile mount sessions"),
    step("start the pool refill"),
    step("begin the settling phase"),
    step("start the control-plane client and the placement owners"),
    step("start the background loops"),
    step("stop: drain, stop the background loops, halt the engine"),
];

/// The control listener's name in the unit's descriptor store.
pub const CONTROL_LISTENER: &str = "control";

/// Reads and validates a node file.
pub fn load(path: &Path) -> Result<NodeConfiguration> {
    let config = |error: BoxError| crate::error::ConfigSnafu { path }.into_error(error);
    let text = std::fs::read_to_string(path)
        .map_err(|error| DaemonError::io("read the node file", path, error))?;
    let configuration = NodeConfiguration::parse(&text).map_err(|e| config(BoxError::new(e)))?;
    configuration
        .validate()
        .map_err(|e| config(BoxError::new(e)))?;
    Ok(configuration)
}

/// Reads the node's CPU template catalog (`cpu.templates`): each file in the CPU template
/// helper's format. A file that cannot be read, or holds no valid template, refuses the start
/// and is named. None where the node names no catalog.
pub fn cpu_catalog(configuration: &NodeConfiguration) -> Result<Option<CpuTemplateCatalog>> {
    let paths = &configuration.cpu.templates;
    if paths.is_empty() {
        return Ok(None);
    }
    let files = paths
        .iter()
        .map(|path| {
            std::fs::read(path)
                .map(|bytes| CatalogFile {
                    name: path.display().to_string(),
                    bytes,
                })
                .map_err(|error| DaemonError::io("read the CPU template", path, error))
        })
        .collect::<Result<Vec<_>>>()?;
    CpuTemplateCatalog::read(&files)
        .map(Some)
        .map_err(boxed("read cpu.templates"))
}

/// The node's incarnation and the host's boot: kept in the run directory, which a host reset
/// clears, so every control process of one host boot serves one incarnation. Linux names the
/// boot by its kernel's boot ID.
pub fn host_boot(run_dir: &Path, configured: Option<&str>) -> Result<StoreIdentity> {
    std::fs::create_dir_all(run_dir).map_err(|error| DaemonError::io("create", run_dir, error))?;
    let path = run_dir.join("incarnation");
    let instance = match configured {
        Some(text) => InstanceId::parse(text).map_err(boxed("read node.instance_uid"))?,
        None => match std::fs::read_to_string(&path) {
            Ok(text) => {
                InstanceId::parse(text.trim()).map_err(boxed("read the kept incarnation"))?
            }
            Err(_) => keep_incarnation(run_dir, &path)?,
        },
    };
    let boot_id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|text| text.trim().to_owned())
        .unwrap_or_else(|_| instance.to_string());
    Ok(StoreIdentity { instance, boot_id })
}

/// Keeps a new incarnation at `path`, unless another process of this boot kept one first: the
/// staged file is the drawer's own and is linked into place only where none is, so two starts
/// that race each serve the one incarnation kept.
fn keep_incarnation(run_dir: &Path, path: &Path) -> Result<InstanceId> {
    let drawn = InstanceId::from_uuid(Uuid::now_v7());
    let staged = run_dir.join(format!(".incarnation.{drawn}.tmp"));
    let kept = std::fs::write(&staged, drawn.to_string()).and_then(|()| {
        match std::fs::hard_link(&staged, path) {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                std::fs::read_to_string(path).map(Some)
            }
            Err(error) => Err(error),
        }
    });
    let _ = std::fs::remove_file(&staged);
    match kept.map_err(|error| DaemonError::io("keep the incarnation in", path, error))? {
        None => Ok(drawn),
        Some(text) => InstanceId::parse(text.trim()).map_err(boxed("read the kept incarnation")),
    }
}

/// One filesystem as the node tells them apart at start: its device and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Filesystem {
    /// The device it is mounted from (`st_dev`).
    pub device: u64,
    /// Its size in MiB.
    pub size_mib: u64,
}

/// The filesystem `dir` is on; none where the directory cannot be read.
pub(crate) fn filesystem_of(dir: &Path) -> Option<Filesystem> {
    // `dev()` answers `st_dev` as u64 on every Unix (macOS keeps it as an i32).
    let device = std::os::unix::fs::MetadataExt::dev(&std::fs::metadata(dir).ok()?);
    let stat = rustix::fs::statvfs(dir).ok()?;
    Some(Filesystem {
        device,
        size_mib: stat.f_blocks.saturating_mul(stat.f_frsize) >> 20,
    })
}

/// The directories the guest volume is measured from: the first data directory, then each other
/// data directory the node file names.
fn guest_dirs(configuration: &NodeConfiguration, data_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![data_dir.to_path_buf()];
    for dir in &configuration.node.data_dirs {
        if !dirs.contains(dir) {
            dirs.push(dir.clone());
        }
    }
    dirs
}

/// Checks at start what only the host's filesystems tell, each directory and mount told apart by
/// its device (`filesystem_of`), never by its path: one data directory on each filesystem, and
/// one configured hydration directory on each; each `capacity.disk.volumes` mount on a filesystem
/// of its own; a volume that holds guests on a data directory's filesystem, and an internal one
/// on none. A data directory's filesystem no volume names is `mixed`, as the guest volume sells
/// it, whichever data directory it holds. A data directory or a mount that cannot be measured is
/// refused, as is a hydration directory none of whose ancestors can (one not made yet is judged
/// by the directory it will be made in).
pub(crate) fn resolve_filesystems(
    configuration: &NodeConfiguration,
    filesystem_of: &dyn Fn(&Path) -> Option<Filesystem>,
) -> Result<()> {
    use agentrun_node_config::VolumeRole as Named;
    let unmeasured = |dir: &Path| {
        DaemonError::refused(format!(
            "the filesystem of {} cannot be measured",
            dir.display()
        ))
    };
    let device = |dir: &Path| {
        filesystem_of(dir)
            .map(|filesystem| filesystem.device)
            .ok_or_else(|| unmeasured(dir))
    };
    let made_in = |dir: &Path| {
        dir.ancestors()
            .find_map(|ancestor| filesystem_of(ancestor).map(|filesystem| filesystem.device))
            .ok_or_else(|| unmeasured(dir))
    };
    let data_dirs = configuration.node.data_dirs();
    let data_devices = one_per_filesystem("node.data_dirs", &data_dirs, &device)?;
    one_per_filesystem("hydration.dirs", &configuration.hydration.dirs, &made_in)?;
    let volumes = &configuration.capacity.disk.volumes;
    let mut named: Vec<(u64, &agentrun_node_config::VolumeSettings)> =
        Vec::with_capacity(volumes.len());
    for volume in volumes {
        let on = device(&volume.mount)?;
        if let Some((_, earlier)) = named.iter().find(|(device, _)| *device == on) {
            return Err(DaemonError::refused(format!(
                "capacity.disk.volumes names {} and {}, which are one filesystem",
                earlier.mount.display(),
                volume.mount.display()
            )));
        }
        let holds_data = data_devices.contains(&on);
        if volume.role.holds_guests() && !holds_data {
            return Err(DaemonError::refused(format!(
                "the volume at {} holds guests and holds no data directory",
                volume.mount.display()
            )));
        }
        if volume.role == Named::Internal && holds_data {
            let dir = data_dirs
                .iter()
                .zip(&data_devices)
                .find(|(_, device)| **device == on)
                .map_or_else(|| volume.mount.clone(), |(dir, _)| dir.clone());
            return Err(DaemonError::refused(format!(
                "{} is on the internal volume {}",
                dir.display(),
                volume.mount.display()
            )));
        }
        named.push((on, volume));
    }
    Ok(())
}

/// The device of each of `dirs`, the entries of `setting`, by `device`: two on one filesystem
/// would be one disk ranked and swept as two, and are refused.
fn one_per_filesystem(
    setting: &str,
    dirs: &[PathBuf],
    device: &dyn Fn(&Path) -> Result<u64>,
) -> Result<Vec<u64>> {
    let mut devices: Vec<u64> = Vec::with_capacity(dirs.len());
    for (index, dir) in dirs.iter().enumerate() {
        let on = device(dir)?;
        if let Some(earlier) = devices.iter().position(|seen| *seen == on) {
            return Err(DaemonError::refused(format!(
                "{setting} names {} and {}, which are one filesystem",
                dirs[earlier].display(),
                dirs[index].display()
            )));
        }
        devices.push(on);
    }
    Ok(devices)
}

/// The guest volume: every data directory's filesystem, counted once, with the role
/// `capacity.disk.volumes` names for it: the volume whose mount is on the same device, never one
/// whose mount is merely a prefix of the directory's path. A filesystem it names no role for is
/// `mixed`, keeping a tenth for the host. An `internal` volume sells nothing. A directory on a
/// filesystem counted already adds nothing, so no disk is sold twice; one whose filesystem
/// cannot be read is left out.
pub(crate) fn guest_volumes(
    configuration: &NodeConfiguration,
    dirs: &[PathBuf],
    filesystem_of: &dyn Fn(&Path) -> Option<Filesystem>,
) -> Vec<GuestVolume> {
    use agentrun_node_config::VolumeRole as Named;
    let named: Vec<(u64, &agentrun_node_config::VolumeSettings)> = configuration
        .capacity
        .disk
        .volumes
        .iter()
        .filter_map(|volume| {
            filesystem_of(&volume.mount).map(|filesystem| (filesystem.device, volume))
        })
        .collect();
    let mut counted: Vec<u64> = Vec::with_capacity(dirs.len());
    let mut volumes = Vec::with_capacity(dirs.len());
    for dir in dirs {
        let Some(filesystem) = filesystem_of(dir) else {
            tracing::warn!(dir = %dir.display(), "a data directory's filesystem was not measured");
            continue;
        };
        if counted.contains(&filesystem.device) {
            continue;
        }
        counted.push(filesystem.device);
        let named = named
            .iter()
            .find(|(device, _)| *device == filesystem.device)
            .map(|(_, volume)| *volume);
        let size_mib = filesystem.size_mib;
        let role = match named.map(|volume| (volume.role, volume.reserve_mib)) {
            None => agentrun_launch::VolumeRole::Mixed {
                reserve_mib: size_mib / 10,
            },
            Some((Named::Sellable, _)) => agentrun_launch::VolumeRole::Sellable,
            Some((Named::Mixed, reserve_mib)) => agentrun_launch::VolumeRole::Mixed {
                reserve_mib: reserve_mib.unwrap_or(size_mib / 10),
            },
            Some((Named::Internal, _)) => continue,
        };
        volumes.push(GuestVolume { size_mib, role });
    }
    volumes
}

/// The host as the node measures it at start: its memory, its CPUs and the guest volume,
/// measured from `dirs` by `filesystem_of`. A node with real guests refuses to start where one
/// of them cannot be measured: what stood in for it would be sold and not be there. The
/// simulated backend, whose guests take nothing of the host, goes on with what it has.
fn launch_facts_over(
    configuration: &NodeConfiguration,
    kind: BackendKind,
    dirs: &[PathBuf],
    filesystem_of: &dyn Fn(&Path) -> Option<Filesystem>,
) -> Result<agentrun_launch::HostFacts> {
    let real = kind != BackendKind::Simulated;
    let measured = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .as_deref()
        .and_then(agentrun_node::parse_meminfo);
    let physical_memory_mib = match measured {
        Some(reading) => reading.total_bytes >> 20,
        None if real => {
            return Err(DaemonError::refused(
                "the host's memory cannot be read from /proc/meminfo".to_owned(),
            ));
        }
        None => 16 * 1_024,
    };
    let logical_cpus = std::thread::available_parallelism()
        .map_or(1, |cpus| u32::try_from(cpus.get()).unwrap_or(u32::MAX));
    if let Some(dir) = (dirs.iter()).find(|dir| real && filesystem_of(dir).is_none()) {
        return Err(DaemonError::refused(format!(
            "the filesystem of the data directory {} cannot be measured",
            dir.display()
        )));
    }
    let mut guest_volumes = guest_volumes(configuration, dirs, filesystem_of);
    if guest_volumes.is_empty() {
        if real {
            return Err(DaemonError::refused(
                "no data directory is on a volume that sells: capacity.disk.volumes names each \
                 `internal`"
                    .to_owned(),
            ));
        }
        guest_volumes.push(GuestVolume::default_mixed(100 * 1_024));
    }
    Ok(agentrun_launch::HostFacts {
        physical_memory_mib,
        logical_cpus,
        guest_volumes,
        // The simulated backend takes a guest's network structurally, as it takes a jail's TAP
        // queues: it sells its slots with no native plane.
        native_networking: configuration.network.native.enabled || kind == BackendKind::Simulated,
        // The simulated backend's guests hold no memory of the host.
        free_page_reporting: kind == BackendKind::Simulated
            || configuration.machine.balloon_free_page_reporting,
    })
}

/// What the node sells, derived from the host and the node file.
pub fn sellable(
    configuration: &NodeConfiguration,
    kind: BackendKind,
    data_dir: &Path,
) -> Result<Charge> {
    derive_sellable(configuration, kind, data_dir).map(|sellable| sellable.ceiling())
}

/// The memory every VMM of the node may hold together, in MiB: the host's physical memory less
/// what the node reserves and what its own components request (the cap of the VMMs' cgroup).
pub fn schedulable_memory_mib(
    configuration: &NodeConfiguration,
    kind: BackendKind,
    data_dir: &Path,
) -> Result<u64> {
    derive_sellable(configuration, kind, data_dir).map(|sellable| sellable.schedulable_memory_mib())
}

fn derive_sellable(
    configuration: &NodeConfiguration,
    kind: BackendKind,
    data_dir: &Path,
) -> Result<Sellable> {
    derive_sellable_over(
        configuration,
        kind,
        &guest_dirs(configuration, data_dir),
        &filesystem_of,
    )
}

/// What the node sells, its guest volume measured from `dirs` by `filesystem_of`.
fn derive_sellable_over(
    configuration: &NodeConfiguration,
    kind: BackendKind,
    dirs: &[PathBuf],
    filesystem_of: &dyn Fn(&Path) -> Option<Filesystem>,
) -> Result<Sellable> {
    let capacity = &configuration.capacity;
    let components = &capacity.components;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let refuse_above_ppm = (capacity.disk.refuse_above.clamp(0.0, 1.0) * PPM as f64) as u64;
    let factor =
        |what: &'static str, factor, max| Overcommit::from_factor(factor, max).map_err(boxed(what));
    let settings = SellableSettings {
        max_sandboxes: configuration.node.max_sandboxes,
        max_network_slots: configuration.admission.max_network_slots,
        cpu_overcommit: factor(
            "read capacity.cpu.overcommit",
            capacity.cpu.overcommit,
            Overcommit::CPU_MAX,
        )?,
        cpu_reserved_millicores: u64::from(capacity.cpu.reserved) * 1_000,
        memory_overcommit: factor(
            "read capacity.memory.overcommit",
            capacity.memory.overcommit,
            Overcommit::MEMORY_MAX,
        )?,
        memory_reserved_mib: capacity.memory.reserved_mib,
        disk_overcommit: factor(
            "read capacity.disk.overcommit",
            capacity.disk.overcommit,
            Overcommit::DISK_MAX,
        )?,
        disk_refuse_above_ppm: refuse_above_ppm,
        disk_node_reserve_mib: capacity.disk.node_reserve_mib,
        components: ComponentRequests {
            memory_mib: components
                .memory_mib()
                .saturating_add(configuration.mounts.held_memory_mib()),
            cpu_millicores: components.cpu_millicores(),
        },
    };
    Sellable::derive(
        &launch_facts_over(configuration, kind, dirs, filesystem_of)?,
        &settings,
    )
    .map_err(boxed("derive what the node sells"))
}

/// The blocking threads the control process may need at once: every lane at its bound, 16
/// archive calls, 2 handoff prefetches, 8 template pulls, 8 restore closures laid out ahead and
/// the 18 resident loops.
pub fn blocking_threads(lanes: &LaneBounds) -> usize {
    lanes.total() + 16 + 2 + 8 + 8 + 18
}

/// The threads of the control process that may spawn a VMM at once: every blocking thread and
/// every refill worker. The spawn block holds two slots for each.
pub fn spawn_threads(configuration: &NodeConfiguration, lanes: &LaneBounds) -> usize {
    let refill = usize::try_from(configuration.pool.refill_concurrency).unwrap_or(usize::MAX);
    blocking_threads(lanes).saturating_add(refill)
}

/// The most blocking threads the runtime makes: a call that holds a lane's place never waits for
/// a thread, however large the lanes are set. The runtime's own default stands below that.
pub fn runtime_blocking_threads(lanes: &LaneBounds) -> usize {
    const RUNTIME_DEFAULT: usize = 512;
    blocking_threads(lanes).max(RUNTIME_DEFAULT)
}

/// The threads the control process may run, by what they are for.
pub fn thread_bound(
    configuration: &NodeConfiguration,
    lanes: &LaneBounds,
    cpus: u32,
) -> agentrun_remote::ThreadBound {
    let count = |threads: usize| u64::try_from(threads).unwrap_or(u64::MAX);
    agentrun_remote::ThreadBound {
        terms: vec![
            (
                "runtime workers",
                u64::from(configuration.node.runtime_threads.max(1)),
            ),
            ("blocking threads", count(blocking_threads(lanes))),
            (
                "placement workers",
                u64::from(configuration.node.placement_workers(cpus)),
            ),
            (
                "pool refill",
                u64::from(configuration.pool.refill_concurrency),
            ),
            (
                "network stock refill",
                u64::from(configuration.pool.slot.refill_workers),
            ),
            ("hydration waiters", 8),
            ("template pulls' images", 40),
            ("diagnostics", 5),
            ("the watch thread and its chores", 7),
            ("the node's own pauses", 4),
            ("launch release", 32),
            ("guests asked at the settling", 16),
            ("handoff publications", 16),
            (
                "helpers with images",
                count(agentrun_node::image_helpers(
                    usize::try_from(cpus).unwrap_or(usize::MAX),
                )),
            ),
            (
                "uploads of template publications",
                count(agentrun_node::PUBLICATIONS_AT_ONCE),
            ),
            // Each capture or move waits for its guest or its target on one thread more, which a
            // kill leaves behind; the last few are the captures of builds and of the sweep.
            (
                "waits that a kill cuts short",
                count(lanes.captures + lanes.starts + lanes.background + 8),
            ),
            // Each guest that is told that it runs on after its capture, on a thread that nobody
            // waits for.
            ("guests told that they run on", count(lanes.captures)),
            // The exits, the leaves, the read-ahead and the read advice, and the 32 that close the
            // KVM VMs held of released VMMs.
            ("the VMM driver's own", 36),
            ("threads of every process", 8),
        ],
    }
}

/// The mappings a process of this host may hold, as the kernel has it now and not as a setup
/// wrote it. `None` where the kernel states no count.
fn map_count() -> Option<u64> {
    let count = std::fs::read_to_string("/proc/sys/vm/max_map_count").ok()?;
    count.trim().parse().ok()
}

/// Has `settings` follow what `count` mappings hold: the largest guest, and the blocks that a
/// guest reports where the node file names no order.
fn settle_mappings(
    settings: &mut EngineSettings,
    configuration: &NodeConfiguration,
    kind: BackendKind,
    count: u64,
) {
    if settings.page_reporting == PageReporting::BySize(None) {
        settings.page_reporting = PageReporting::BySize(Some(count));
    }
    let reports = match kind {
        // Firecracker maps a zero block in the place of each that its guest gives back.
        BackendKind::Firecracker => {
            (configuration.machine.balloon_free_page_reporting).then_some(settings.page_reporting)
        }
        BackendKind::CloudHypervisor | BackendKind::Simulated => None,
    };
    settings.mapping_bound_mib = mapping_bound_mib(count, reports);
}

/// The lanes of `configuration` on this host, as the engine resolves them.
pub fn host_lanes(configuration: &NodeConfiguration) -> LaneBounds {
    let cpus = std::thread::available_parallelism()
        .map_or(1, |cpus| u32::try_from(cpus.get()).unwrap_or(u32::MAX));
    LaneBounds::of(&configuration.node, cpus)
}

/// The descriptors the control process needs at most: eight for each sandbox, 4,096 besides, two
/// for each thread that may spawn (the spawn block's slots), and what its pools hold at their
/// fullest.
pub fn descriptor_need(configuration: &NodeConfiguration, lanes: &LaneBounds) -> u64 {
    let threads = u64::try_from(spawn_threads(configuration, lanes)).unwrap_or(u64::MAX);
    8 * configuration.node.max_sandboxes + 4_096 + 2 * threads + pool_descriptors(configuration)
}

/// The descriptors of full pools: three for each pooled VMM (its pidfd, its leaf's limit, its TAP
/// queue), one for each stocked network slot and each worker that builds one, and one for each
/// ready cgroup leaf. The process pool holds its high watermark, or the floors of its partitions
/// where they are more.
fn pool_descriptors(configuration: &NodeConfiguration) -> u64 {
    let pool = &configuration.pool;
    let low = u64::from(pool.process.low_watermark);
    let resizable = low.saturating_mul(u64::from(pool.process.resizable_percent)) / 100;
    let floors = 2 * low + 2 * resizable;
    let vmms = u64::from(pool.process.high_watermark).max(floors);
    3 * vmms
        + u64::from(pool.slot.high_watermark)
        + u64::from(pool.slot.refill_workers)
        + u64::from(pool.process.ready_leaves)
}

/// Raises the open-descriptor limit to its hard limit; refused where the hard limit is below
/// `need`.
pub fn raise_descriptor_limit(need: u64) -> Result<u64> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    let hard = limit.maximum.unwrap_or(u64::MAX);
    if hard < need {
        return Err(DaemonError::refused(format!(
            "the open-descriptor hard limit {hard} is below the {need} the node may hold"
        )));
    }
    if limit.current.is_some_and(|current| current < hard) {
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: limit.maximum,
                maximum: limit.maximum,
            },
        )
        .map_err(|error| {
            DaemonError::refused(format!("the kernel refuses {hard} descriptors: {error}"))
        })?;
    }
    Ok(hard)
}

/// The memory protection a unit's cgroup holds, from its `memory.low` or `memory.min` text.
pub fn read_protection(text: &str) -> Option<u64> {
    let text = text.trim();
    if text == "max" {
        return Some(u64::MAX);
    }
    text.parse::<u64>().ok().map(|bytes| bytes >> 20)
}

/// Each unit whose cgroup holds a memory protection other than its request: (unit, held MiB,
/// requested MiB). A unit `held` does not know is not running and is not judged.
pub fn protection_mismatches(
    configuration: &NodeConfiguration,
    held: impl Fn(&str, MemoryProtection) -> Option<u64>,
) -> Vec<(&'static str, u64, u64)> {
    configuration
        .capacity
        .components
        .unit_memory_protection()
        .into_iter()
        .filter_map(|(unit, protection)| {
            let wanted = match protection {
                MemoryProtection::Low(mib) | MemoryProtection::Min(mib) => mib,
            };
            let found = held(unit, protection)?;
            (found != wanted).then_some((unit, found, wanted))
        })
        .collect()
}

/// The protection a running unit's cgroup holds, under the system slice.
fn unit_protection(unit: &str, protection: MemoryProtection) -> Option<u64> {
    let file = match protection {
        MemoryProtection::Low(_) => "memory.low",
        MemoryProtection::Min(_) => "memory.min",
    };
    let path = Path::new(crate::backend::CGROUP_MOUNT)
        .join("system.slice")
        .join(unit)
        .join(file);
    read_protection(&std::fs::read_to_string(path).ok()?)
}

/// Opens the node store, waiting in place (1 s doubling to 30 s) while its filesystem refuses
/// writes; any other failure refuses the start.
pub fn open_store<B: Backend>(
    settings: &EngineSettings,
    identity: &StoreIdentity,
    patience: Duration,
    manager: &Manager,
) -> Result<NodeStore> {
    let mut wait = Duration::from_secs(1);
    let until = std::time::Instant::now() + patience;
    loop {
        match Engine::<B>::open_store(
            StoreConfig::new(&settings.system_dir),
            identity.clone(),
            settings,
        ) {
            Ok(store) => return Ok(store),
            Err(error) if error.is_store_degraded() && std::time::Instant::now() < until => {
                tracing::warn!(%error, "the node store's filesystem refuses writes: waiting");
                // The start takes longer than the unit's start bound would allow.
                manager.notify(&[
                    Notice::ExtendTimeout(wait + Duration::from_secs(30)),
                    Notice::Status("the node store's filesystem refuses writes".to_owned()),
                ]);
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_secs(30));
            }
            Err(error) => return Err(boxed("open the node store")(error)),
        }
    }
}

fn listener_mode(transport: Transport) -> ListenerMode {
    match transport {
        Transport::LoopbackCleartext => ListenerMode::LoopbackCleartext,
        Transport::TrustedProxy => ListenerMode::TrustedProxy,
        Transport::Permissive => ListenerMode::Permissive,
        Transport::Tls => ListenerMode::Tls,
    }
}

fn read_token(path: Option<&PathBuf>) -> Result<Option<String>> {
    path.map(|path| {
        agentrun_tls::read_secret_file(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
            .map_err(boxed("read a credential"))
    })
    .transpose()
}

/// A standalone tenant's bearer, from its file or its environment variable.
fn tenant_token(source: &TokenSource) -> Result<String> {
    match source {
        TokenSource::File(path) => read_token(Some(path)).map(Option::unwrap_or_default),
        TokenSource::Env(variable) => std::env::var(variable)
            .map(|token| token.trim().to_owned())
            .map_err(|error| DaemonError::refused(format!("read ${variable}: {error}"))),
    }
}

/// The writers and the folds that `local_cow` asks for.
fn apply_disk_settings(
    local: &mut LocalSettings,
    configuration: &NodeConfiguration,
) -> agentrun_chains::Result<()> {
    let cow = &configuration.local_cow;
    local.writer.allocate_ahead =
        agentrun_chains::writer::allocate_ahead_shift(cow.allocate_ahead_kib)?;
    local.fold = agentrun_chains::FoldPolicy::new(cow.fold_fanin as usize, cow.hold_most as usize)?;
    Ok(())
}

/// The settings that a guest's memory depends on, in one line with their values: the density
/// bench copies it from the node's log into its report, where it proves what ran.
fn memory_settings(configuration: &NodeConfiguration, lower_dax: bool) -> String {
    let machine = &configuration.machine;
    let order = (machine.page_reporting_order)
        .map_or_else(|| "by_size".to_owned(), |order| order.to_string());
    format!(
        "what a guest's memory depends on: machine.page_reporting_order={order} \
         machine.trim_free_lists_secs={} machine.given_back_huge_pages={} \
         remote_block.lower_dax={lower_dax}",
        machine.trim_free_lists_secs, machine.given_back_huge_pages
    )
}

/// How a restore opens the memory that the remote process serves: a device of the shape that
/// process keeps started ahead, which it reads from the same settings; or, with `pager`, no device
/// where that process has a pager.
fn memory_open(configuration: &NodeConfiguration, pager: bool) -> MemoryOpen {
    use agentrun_node_channel::records::backing::Playback as Played;
    use agentrun_node_config::Playback;
    let memory = &configuration.remote_memory;
    let device = &configuration.remote_block.device;
    let playback_mib = match memory.playback_budget_mib {
        0 => 1_024,
        mib => mib,
    };
    MemoryOpen {
        queues: u16::try_from(memory.device_queues).unwrap_or(u16::MAX),
        queue_depth: u16::try_from(device.queue_depth).unwrap_or(u16::MAX),
        max_io_bytes: u32::try_from(device.max_io_bytes).unwrap_or(u32::MAX),
        fault_deadline_ms: configuration
            .remote_read
            .guest_read_deadline_secs
            .saturating_mul(1_000),
        playback: match memory.playback {
            Playback::Off => Played::Off,
            Playback::NewestGeneration => Played::NewestGeneration,
            Playback::Recorded => Played::Recorded,
            Playback::RecordedOrNewest => Played::RecordedOrNewest,
        },
        playback_budget_pages: playback_mib.saturating_mul((1 << 20) / 4_096),
        playback_install: memory.playback_install,
        prefetch_pages: memory.prefetch_pages,
        pager,
    }
}

/// The standalone node's ticket signer: the seed `auth.ticket_seed_file` holds, under
/// `auth.ticket_kid`; none on a managed node. A node whose `auth.ticket_keys` does not list
/// the public half of its seed under that kid refuses to start: no verifier would accept its
/// tickets.
pub fn ticket_issuer(configuration: &NodeConfiguration) -> Result<Option<TicketIssuer>> {
    let auth = &configuration.auth;
    if configuration.node.managed {
        return Ok(None);
    }
    let (Some(seed), Some(kid)) = (&auth.ticket_seed_file, &auth.ticket_kid) else {
        return Ok(None);
    };
    let text = read_token(Some(seed))?.unwrap_or_default();
    let kid = KeyId::parse(kid).map_err(boxed("read auth.ticket_kid"))?;
    let issuer =
        TicketIssuer::from_seed_text(kid, &text).map_err(boxed("read auth.ticket_seed_file"))?;
    let lives = u32::try_from(auth.ticket_ttl_secs).unwrap_or(u32::MAX);
    let issuer = issuer
        .with_connect_ttl_secs(lives)
        .map_err(boxed("read auth.ticket_ttl_secs"))?;
    let own = issuer.issuer_key();
    let listed = auth
        .ticket_keys
        .iter()
        .filter(|key| key.kid == kid.as_str())
        .any(|key| {
            std::fs::read_to_string(&key.public_key_file)
                .ok()
                .and_then(|text| IssuerKey::from_file_text(&key.kid, &text).ok())
                .is_some_and(|key| key.public_key() == own.public_key())
        });
    if !listed {
        return Err(DaemonError::refused(format!(
            "auth.ticket_keys lists no public key of {kid} that is the public half of auth.ticket_seed_file"
        )));
    }
    Ok(Some(issuer))
}

/// The development profile's ticket key: where the node file names a seed that does not
/// exist, a fresh seed (mode 0600) and its public half at the file `auth.ticket_keys` names
/// under the same kid.
pub fn mint_dev_ticket_key(configuration: &NodeConfiguration) -> Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let auth = &configuration.auth;
    let (Some(seed_file), Some(kid)) = (&auth.ticket_seed_file, &auth.ticket_kid) else {
        return Ok(());
    };
    if std::fs::symlink_metadata(seed_file).is_ok() {
        return Ok(());
    }
    let seed: [u8; 32] = agentrun_node::random_bytes()
        .map_err(|error| DaemonError::io("read random bytes for", seed_file, error))?;
    let kid_id = KeyId::parse(kid).map_err(boxed("read auth.ticket_kid"))?;
    let public = TicketIssuer::new(kid_id, &seed)
        .issuer_key()
        .public_key_text();
    if let Some(dir) = seed_file.parent() {
        std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(seed_file)
        .and_then(|mut file| file.write_all(TicketIssuer::seed_text(&seed).as_bytes()))
        .map_err(|error| DaemonError::io("write", seed_file, error))?;
    for key in auth.ticket_keys.iter().filter(|key| &key.kid == kid) {
        if let Some(dir) = key.public_key_file.parent() {
            std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
        }
        std::fs::write(&key.public_key_file, &public)
            .map_err(|error| DaemonError::io("write", &key.public_key_file, error))?;
    }
    Ok(())
}

/// The program and the toolkits directory of the node's confined work (publications and
/// toolkit builds): its own binary where it was launched by the absolute path `argv0`, and
/// `toolkits/` under its artifact root, the configured one or the default.
pub fn confined_work(
    configuration: &NodeConfiguration,
    argv0: Option<PathBuf>,
) -> Option<(PathBuf, PathBuf)> {
    let program = argv0.filter(|path| path.is_absolute())?;
    Some((program, configuration.artifact_root().join("toolkits")))
}

/// Where a child over hostile bytes goes and as whom: the node's empty network namespace, as the
/// build's account. A node of the simulated backend has neither and runs no guest.
fn child_hold(kind: BackendKind, netns: &Path) -> Result<Option<crate::command::Held>> {
    if kind == BackendKind::Simulated {
        return Ok(None);
    }
    let passwd = std::fs::read_to_string("/etc/passwd")
        .map_err(|error| DaemonError::io("read", "/etc/passwd", error))?;
    Ok(Some(crate::command::Held {
        netns: netns.to_path_buf(),
        user: crate::children::build_account(&passwd)?,
    }))
}

/// The bounds of the placement service: `workers` run the creates, the rest is as set.
fn placement_bounds(workers: u64, set: &PlacementSettings) -> PlacementBounds {
    let bound = |of: u64| usize::try_from(of).unwrap_or(usize::MAX);
    PlacementBounds {
        workers: bound(workers),
        worker_queue_capacity: bound(set.worker_queue_capacity),
        event_capacity: bound(set.event_capacity),
        queue: agentrun_placement_actor::ActorSettings {
            tickets: bound(set.tickets),
            tickets_per_scheduler: bound(set.tickets_per_scheduler),
            tickets_per_tenant: bound(set.tickets_per_tenant),
            live_offers: bound(set.live_offers),
            scheduling_classes: bound(set.scheduling_classes),
            ..agentrun_placement_actor::ActorSettings::default()
        },
    }
}

/// The address the node's data plane is dialed at, as a record names it: the ingress
/// listener's advertised address, else the listener; none for a Unix listener.
pub fn data_plane_address(configuration: &NodeConfiguration) -> String {
    let ingress = &configuration.network.ingress;
    let authority = match (&ingress.advertise, &ingress.listen) {
        (Some(advertise), _) => advertise.clone(),
        (None, Listen::Tcp(address)) => address.to_string(),
        (None, Listen::Unix(_)) => return String::new(),
    };
    let scheme = match ingress.transport {
        Transport::LoopbackCleartext | Transport::TrustedProxy => "http",
        Transport::Permissive | Transport::Tls => "https",
    };
    format!("{scheme}://{authority}")
}

/// What the host probe found, as the node's info reports it.
fn api_host_facts(real: bool) -> agentrun_node_api::HostFacts {
    agentrun_node_api::HostFacts {
        kvm: real && Path::new("/dev/kvm").exists(),
        page_size: rustix::param::page_size() as u64,
        soft_dirty: real && Path::new("/proc/self/clear_refs").exists(),
    }
}

/// The control process's metrics: every collection of the crates it runs, served on the
/// control listener.
static REGISTRY: Registry = Registry::new();

/// The export of the control process's metrics to files, as `[metrics]` states it.
pub fn metrics_export(configuration: &NodeConfiguration) -> ExportSettings {
    let metrics = &configuration.metrics;
    ExportSettings {
        exit_snapshot: metrics.exit_snapshot,
        exit_file: metrics.exit_file(&configuration.node.run_dir),
        periodic: metrics.periodic.as_ref().map(|periodic| PeriodicExport {
            interval_secs: periodic.interval_secs,
            file: periodic.file.clone(),
        }),
    }
}

/// Sets the node API's default network from `network.default_policy`: a table that is no
/// network policy document refuses the start.
pub fn set_default_network(
    settings: &mut NodeApiSettings,
    configuration: &NodeConfiguration,
) -> Result<()> {
    let policy = configuration
        .network
        .default_policy
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| {
            DaemonError::refused(format!("network.default_policy is not a table: {error}"))
        })?;
    settings
        .set_default_network(policy.as_ref())
        .map_err(|error| DaemonError::refused(error.to_string()))
}

fn control_metrics<B: Backend>() -> &'static Registry {
    REGISTRY.register_collection(&agentrun_node::METRICS);
    REGISTRY.register_collection(&agentrun_node::PHASES);
    REGISTRY.register_collection(&crate::preemption::METRICS);
    REGISTRY.register(&CAPABILITY_ENABLED);
    for collection in B::metric_collections() {
        REGISTRY.register_collection(*collection);
    }
    REGISTRY.register_collection(&agentrun_node_store::METRICS);
    REGISTRY.register_collection(&agentrun_net::NET_METRICS);
    REGISTRY.register_collection(&agentrun_mounts::METRICS);
    REGISTRY.register_collection(&agentrun_publication::METRICS);
    REGISTRY.register_collection(&agentrun_publication::ENCODE_METRICS);
    agentrun_tls::register_metrics(&REGISTRY);
    &REGISTRY
}

/// The executable an egress worker runs from: `network.native.workers.binary` where set, else
/// the control process's `argv[0]` as it was given, which must be absolute. Never the running
/// image (`/proc/self/exe`) nor a resolved link: replacing the installed file must be seen as a
/// new version.
pub fn worker_executable(
    configuration: &NodeConfiguration,
    argv0: Option<PathBuf>,
) -> Result<PathBuf> {
    if let Some(binary) = &configuration.network.native.workers.binary {
        return Ok(binary.clone());
    }
    match argv0 {
        Some(path) if path.is_absolute() => Ok(path),
        _ => Err(DaemonError::refused(
            "network.native.workers.binary is required when agentrund is not launched by absolute path",
        )),
    }
}

/// How often the worker supervisor looks at its groups, off the create path.
pub const WORKERS_EVERY: Duration = Duration::from_secs(1);

/// Runs `pass` over the supervisor's groups every [`WORKERS_EVERY`] until `stop`, on a blocking
/// thread: a start and a stop wait for the service manager.
async fn each_second_over_workers(
    supervisor: Arc<EgressSupervisor>,
    versions: Arc<Versions>,
    stop: CancellationToken,
    pass: fn(&EgressSupervisor, &Versions),
) {
    let mut tick = tokio::time::interval(WORKERS_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let (supervisor, versions) = (Arc::clone(&supervisor), Arc::clone(&versions));
        let _ = tokio::task::spawn_blocking(move || pass(&supervisor, &versions)).await;
    }
}

/// The archive calls of a managed node to its cell over `client`, the client the control-plane
/// link shares (so an answer `node_registration_required` to an archive call registers the node
/// again); none on a standalone node, which archives nothing.
pub fn cell_archives<B: Backend>(
    client: Option<CellClient>,
    system_dir: &Path,
    interfaces: Arc<OnceLock<agentrun_node_api::WeakNodeApi<B>>>,
) -> Option<Arc<dyn ArchiveAuthority>> {
    let client = client?;
    Some(Arc::new(CellArchives::new(
        client,
        AttemptNames::under(system_dir),
        interfaces,
        tokio::runtime::Handle::current(),
    )))
}

/// The architecture of the guests this host runs: its own.
fn host_architecture() -> agentrun_vmm_ir::GuestArch {
    if cfg!(target_arch = "aarch64") {
        agentrun_vmm_ir::GuestArch::Aarch64
    } else {
        agentrun_vmm_ir::GuestArch::X86_64
    }
}

/// The node's guest kit, where the node file names `vmm.tools_drive`: the drive read for the
/// node's runtime (a kernel-booted guest's tools drive, a UEFI guest's system agent disk) and
/// hashed against its attestation, the backend's kernel's switcher revision read from its own
/// (a kernel whose bytes are not its attestation's fails the start; a UEFI node reads none),
/// the backend's base line and the machine's default size. A switcher revision other than the
/// drive's sentry revision leaves the backend without the sentry, which is logged.
pub fn guest_kit(
    configuration: &NodeConfiguration,
    kind: BackendKind,
) -> Result<Option<agentrun_node::GuestKit>> {
    let vmm = &configuration.vmm;
    let Some(drive) = &vmm.tools_drive else {
        if !configuration.template.artifacts.is_empty() {
            tracing::warn!(
                "vmm.tools_drive is not named: the node file's templates are not registered"
            );
        }
        return Ok(None);
    };
    let (backend, kernel) = match kind {
        BackendKind::Firecracker => (
            agentrun_node_config::Backend::Firecracker,
            vmm.firecracker.kernel.as_deref(),
        ),
        BackendKind::CloudHypervisor => (
            agentrun_node_config::Backend::CloudHv,
            vmm.cloud_hv.kernel.as_deref(),
        ),
        BackendKind::Simulated => (agentrun_node_config::Backend::Simulated, None),
    };
    let base = agentrun_node::GuestBase::of_node_file(
        &configuration.control(),
        backend,
        host_architecture(),
    )
    .map_err(boxed("build the guest kit"))?;
    let read = agentrun_node::read_tools_drive(drive, &base.runtime)
        .and_then(|read| read.check_plain().map(|()| read))
        .map_err(boxed("read vmm.tools_drive"))?;
    let sdk = vmm
        .tools_drive_envd
        .as_deref()
        .map(|drive| {
            agentrun_node::read_tools_drive(drive, &base.runtime)
                .and_then(|read| read.check_sdk().map(|()| read))
                .map_err(boxed("read vmm.tools_drive_envd"))
        })
        .transpose()?;
    // A UEFI guest boots its firmware: it has no kernel switcher to read.
    let kernel = kernel.filter(|_| base.runtime.boot == agentrun_vmm_ir::GuestBoot::LinuxKernel);
    let switcher = kernel
        .map(agentrun_node::kernel_switcher)
        .transpose()
        .map_err(boxed("read the kernel's attestation"))?
        .flatten();
    if let (Some(sentry), Some(switcher)) = (&read.sentry_revision, &switcher)
        && sentry != switcher
    {
        tracing::warn!(
            sentry = %sentry,
            switcher = %switcher,
            backend = kind.as_str(),
            "the kernel's switcher is not the drive's sentry: this backend runs no sentry guest"
        );
    }
    let kit = base
        .with_tools(read.tools)
        .with_sentry(read.sentry_revision, switcher)
        .with_sdk(sdk);
    Ok(Some(kit))
}

/// The node's guest base: the backend's kernel and base command line, the machine's default
/// size and the template section's disk modes, for the guests of the host's architecture.
pub fn guest_base(
    configuration: &NodeConfiguration,
    kind: BackendKind,
) -> Result<agentrun_node::GuestBase> {
    let backend = match kind {
        BackendKind::Firecracker => agentrun_node_config::Backend::Firecracker,
        BackendKind::CloudHypervisor => agentrun_node_config::Backend::CloudHv,
        BackendKind::Simulated => agentrun_node_config::Backend::Simulated,
    };
    agentrun_node::GuestBase::of_node_file(&configuration.control(), backend, host_architecture())
        .map_err(boxed("build the guest base"))
}

/// The watchdog's verdict: whether the process makes progress.
type Verdict = Box<dyn Fn() -> bool + Send + Sync>;

/// What the control process decided of its host at step 9.
#[derive(Debug)]
struct Qualified {
    capabilities: HostCapabilities,
    host: Option<HostFacts>,
    netns: PathBuf,
}

fn qualify(kind: BackendKind, configuration: &NodeConfiguration) -> Result<Qualified> {
    let wanted = match kind {
        BackendKind::Simulated => Vec::new(),
        real => decided_capabilities(Process::Control, Some(real), configuration),
    };
    let mut prober = HostProber::new(probe_context(Some(configuration)));
    // The proofs boot the node's guest kernel, and a host whose KVM is refused boots none.
    if kind != BackendKind::Simulated && prober.probe(HostCapability::Kvm).present {
        let pvm = crate::guest_kernel::is_pvm_host();
        if let Some(refusal) = crate::guest_kernel::refusal(kind, configuration, pvm) {
            return Err(DaemonError::refused(refusal));
        }
    }
    // The backend's own proofs that need no node host answer before the decision, as its
    // probes.
    prove_at_start(kind, &mut prober, &wanted, configuration);
    let capabilities =
        HostCapabilities::decide(Process::Control, &wanted, &prober, &CAPABILITY_ENABLED)
            .map_err(boxed("qualify the host"))?;
    for warning in prober.warnings() {
        tracing::warn!("{warning}");
    }
    if kind == BackendKind::Simulated {
        return Ok(Qualified {
            capabilities,
            host: None,
            netns: PathBuf::new(),
        });
    }
    crate::preemption::look();
    Ok(Qualified {
        capabilities,
        host: Some(HostFacts::read(
            &crate::backend::vmm_account(configuration, kind).account_group,
        )?),
        netns: vmm_namespace(configuration)?,
    })
}

/// The running control process.
pub struct ControlProcess<B: Backend> {
    engine: Engine<B>,
    api: NodeApi<B>,
    control: SocketAddr,
    facts: Option<SocketAddr>,
    servers: Vec<JoinHandle<()>>,
    draining: CancellationToken,
    stop_drain: Duration,
    background: Option<Background>,
    recovery: Option<JoinHandle<Result<()>>>,
    net: Arc<NetPlane>,
    topology: Arc<SlotTopology>,
    egress: Option<Arc<EgressSupervisor>>,
    native: Option<Arc<crate::native::NativeNetwork>>,
    manager: Arc<Manager>,
    watchdog: CancellationToken,
    exporter: Option<Exporter>,
}

impl<B: Backend> std::fmt::Debug for ControlProcess<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlProcess")
            .field("backend", &B::KIND)
            .field("control", &self.control)
            .field("facts", &self.facts)
            .finish_non_exhaustive()
    }
}

async fn bind(
    listen: SocketAddr,
    transport: Transport,
    identity: Option<HopIdentity>,
) -> Result<HopListener> {
    HopListener::bind(
        listen,
        ListenerSettings::new(
            listener_mode(transport),
            agentrun_tls::PeerCertificates::Required,
        ),
        identity,
    )
    .await
    .map_err(boxed("bind a listener"))
}

/// The control listener: the one the descriptor store kept where its address is the one the
/// node file names, else a fresh bind of that address, given to the descriptor store so the next
/// process serves the dials that wait across its restart.
pub fn control_listener(
    kept: Option<std::net::TcpListener>,
    listen: SocketAddr,
    transport: Transport,
    identity: Option<HopIdentity>,
    manager: &Manager,
) -> Result<HopListener> {
    use std::os::fd::AsFd as _;
    let settings = ListenerSettings::new(
        listener_mode(transport),
        agentrun_tls::PeerCertificates::Required,
    );
    let is_wanted = |kept: &std::net::TcpListener| {
        kept.local_addr()
            .is_ok_and(|bound| bound == listen || (listen.port() == 0 && bound.ip() == listen.ip()))
    };
    let mut moved = false;
    let kept = match kept {
        Some(kept) if !is_wanted(&kept) => {
            moved = true;
            tracing::info!("the kept control listener is not api.listen: it is let go");
            drop(kept);
            // Left in the store, it would come back at every start in place of the new one.
            manager.forget(CONTROL_LISTENER);
            None
        }
        kept => kept,
    };
    let listener = match kept {
        Some(kept) => kept,
        None => {
            settings
                .mode
                .check(listen, identity.as_ref())
                .map_err(boxed("bind a listener"))?;
            let bind = || std::net::TcpListener::bind(listen);
            let fresh = if moved {
                agentrun_owner_ingress::bind_once_closed(bind)
            } else {
                bind()
            };
            let fresh =
                fresh.map_err(|error| DaemonError::refused(format!("bind {listen}: {error}")))?;
            manager.store(CONTROL_LISTENER, fresh.as_fd());
            fresh
        }
    };
    HopListener::from_std(listener, settings, identity).map_err(boxed("serve a listener"))
}

fn spawn_server(
    listener: HopListener,
    router: axum::Router,
    draining: &CancellationToken,
    what: &'static str,
) -> JoinHandle<()> {
    let draining = draining.clone();
    tokio::spawn(async move {
        let served = axum::serve(listener, router)
            .with_graceful_shutdown(async move { draining.cancelled().await })
            .await;
        if let Err(error) = served {
            tracing::error!(%error, "the {what} listener failed");
        }
    })
}

impl<B: Backend> ControlProcess<B> {
    /// Runs the start order over `configuration` on the current runtime, telling `manager`
    /// where it is.
    pub async fn start(
        configuration: NodeConfiguration,
        manager: Arc<Manager>,
    ) -> Result<ControlProcess<B>> {
        let mut progress = Progress::new("control", START_ORDER, &manager);
        let real = B::KIND != BackendKind::Simulated;
        progress.enter("validate the configuration");
        configuration
            .validate()
            .map_err(boxed("validate the configuration"))?;
        // The catalog is read once, here: the engine's driver qualifies it.
        let cpu_catalog = cpu_catalog(&configuration)?;
        // An egress worker's executable is settled before anything starts: a node that cannot
        // name it refuses to start.
        let worker_source = if configuration.network.native.enabled {
            Some(worker_executable(
                &configuration,
                std::env::args_os().next().map(PathBuf::from),
            )?)
        } else {
            None
        };
        let node = &configuration.node;
        let data_dir = node
            .data_dirs()
            .into_iter()
            .next()
            .unwrap_or_else(|| node.system_dir.clone());
        let data_dirs = node.data_dirs();
        for dir in [&node.system_dir, &node.run_dir, &data_dir]
            .into_iter()
            .chain(&data_dirs)
        {
            std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
        }
        // Each directory and volume is judged by the filesystem it is on, once they exist.
        resolve_filesystems(&configuration, &filesystem_of)?;
        let ceiling = sellable(&configuration, B::KIND, &data_dir)?;
        let machine = &configuration.machine;
        if !machine.fits_sellable(ceiling.vcpu_millicores(), ceiling.memory_mib()) {
            tracing::warn!(
                max_vcpus = machine.max_vcpus,
                max_mem_mib = machine.max_mem_mib,
                sellable_vcpu_millicores = ceiling.vcpu_millicores(),
                sellable_memory_mib = ceiling.memory_mib(),
                "one sandbox of the largest shape does not fit this node, which refuses it for good"
            );
        }
        let cpus = std::thread::available_parallelism()
            .map_or(1, |cpus| u32::try_from(cpus.get()).unwrap_or(u32::MAX));
        let mut settings = EngineSettings::from_control(&configuration.control(), cpus, ceiling)
            .map_err(boxed("settle the engine's settings"))?;
        if B::KIND == BackendKind::Firecracker && crate::guest_kernel::is_pvm_host() {
            let overhead = configuration.capacity.overhead;
            settings.charge_policy = settings
                .charge_policy
                .with_shadow_pages(overhead.pvm_shadow_charge_per_guest_gib_mib);
        }
        // A simulated guest maps nothing.
        let count = (B::KIND != BackendKind::Simulated)
            .then(map_count)
            .flatten();
        if let Some(count) = count {
            settle_mappings(&mut settings, &configuration, B::KIND, count);
            let bound = settings.mapping_bound_mib;
            if count < crate::setup::MAP_COUNT {
                tracing::warn!(
                    count,
                    wanted = crate::setup::MAP_COUNT,
                    "vm.max_map_count is below what the host setup writes: guests give back less memory, and one that booted on a node with the whole count may not run here"
                );
            }
            if bound < machine.max_mem_mib {
                tracing::warn!(
                    mapping_bound_mib = bound,
                    max_mem_mib = machine.max_mem_mib,
                    "vm.max_map_count holds no guest of the largest size: a larger one than the bound is refused"
                );
            }
        }
        // The node's own templates boot from its guest kit: its tools drive and its kernel,
        // read and checked against their attestations once, at start.
        settings.guest = guest_kit(&configuration, B::KIND)?;
        settings.has_data_plane = !data_plane_address(&configuration).is_empty();
        // A registered template boots the tools and kernel its version pins over the node's
        // own guest base.
        let base = guest_base(&configuration, B::KIND)?;
        if real {
            tracing::info!(
                backend = B::KIND.as_str(),
                kept = %base.kernel_features_kept(),
                "what a cold-booted guest keeps of each kernel feature"
            );
        }
        settings.guest_base = Some(base);
        // The configured root, else the default one: the toolkit builds write where the engine
        // reads toolkit images.
        settings.artifact_root = Some(configuration.artifact_root());
        settings.durable_origin = crate::cell::origins_of(&configuration).into_iter().next();
        // The remote process keeps its named-peer imports beside its first hydration directory.
        let remote = crate::remote::settings(&configuration);
        settings.hydration_dirs = crate::remote::hydration_dirs(&configuration, &remote);
        settings.template_dirs = configuration.template.object_dirs();
        settings.serve_held_images = configuration.remote_block.serve_held_images;
        settings.hydration_automatic = configuration.hydration.automatic;
        settings.hydration_max_fills =
            usize::try_from(configuration.hydration.max_fills).unwrap_or(usize::MAX);
        settings.hydration_disk_delay =
            std::time::Duration::from_secs(configuration.hydration.disk_delay_secs);
        settings.hydration_max_bytes = configuration.hydration.max_bytes;
        settings.hydration_hot_memory_cap_bytes = configuration.hydration.hot_memory_cap_bytes;
        settings.hydration_hot_disk_cap_bytes = configuration.hydration.hot_disk_cap_bytes;
        settings.hydration_hot_image_cap_bytes = configuration.hydration.hot_image_cap_bytes;
        settings.hydration_hot_budget_bytes = configuration.hydration.hot_budget_bytes;
        settings.hydration_hot_idle = std::time::Duration::from_secs(
            u64::from(configuration.hydration.hot_idle_days) * 24 * 60 * 60,
        );
        settings.peer_imports = settings
            .hydration_dirs
            .first()
            .and_then(|dir| dir.parent())
            .map(|dir| dir.join(agentrun_remote::compose::IMPORTS_DIR));
        // The disk guard evicts from the sparse chunk cache the remote process reads and fills.
        settings.sparse_cache_dir = Some(crate::remote::sparse_cache_dir(&configuration));
        settings.sparse_cache_max_bytes = configuration.remote_block.sparse_cache_max_bytes;

        progress.enter("raise the open-descriptor limit");
        let descriptors = descriptor_need(&configuration, &settings.lanes);
        match raise_descriptor_limit(descriptors) {
            Ok(_) => {}
            Err(error) if !real => tracing::warn!(%error, "the development profile runs on"),
            Err(error) => return Err(error),
        }

        progress.enter("take the listeners systemd kept");
        // A kept control listener is served as it is, so a dial waiting in its backlog across
        // the restart is answered.
        let kept_control = manager
            .take_inherited(CONTROL_LISTENER)
            .map(std::net::TcpListener::from);

        progress.enter("start the progress marks and the watchdog feed");
        // Until the engine exists, a start that walks its steps makes progress; from then on
        // the engine's own verdict feeds the watchdog: that it runs, and that no mark stands.
        let marks = Arc::new(agentrun_node::progress::Progress::new());
        progress.mark(Arc::clone(&marks));
        let verdict: Arc<std::sync::OnceLock<Verdict>> = Arc::new(std::sync::OnceLock::new());
        let watchdog = CancellationToken::new();
        // A start that fails stops feeding.
        let feeding = watchdog.clone().drop_guard();
        {
            let manager = Arc::clone(&manager);
            let verdict = Arc::clone(&verdict);
            let stop = watchdog.clone();
            tokio::spawn(async move {
                let alive = move || verdict.get().is_none_or(|alive| alive());
                manager.feed_watchdog(alive, stop).await;
            });
        }

        progress.enter("derive what the node sells and check the units' memory protection");
        if real {
            let mismatches = protection_mismatches(&configuration, unit_protection);
            if let Some((unit, held, wanted)) = mismatches.first() {
                return Err(DaemonError::refused(format!(
                    "{unit} protects {held} MiB of memory, not the {wanted} MiB capacity.components requests"
                )));
            }
        }

        progress.enter("create the directories and open the node store");
        let identity = host_boot(&node.run_dir, node.instance_uid.as_deref())?;
        let open_settings = settings.clone();
        let store_identity = identity.clone();
        let told = Arc::clone(&manager);
        let store = tokio::task::spawn_blocking(move || {
            open_store::<B>(
                &open_settings,
                &store_identity,
                Duration::from_secs(300),
                &told,
            )
        })
        .await
        .map_err(|error| DaemonError::refused(format!("the store's opening ended: {error}")))??;
        // The first egress worker group is prepared while the start goes on: retaining the
        // executable and starting the group overlap the steps up to the one that waits for it.
        let versions =
            worker_source.map(|source| Arc::new(Versions::new(configuration.clone(), source)));
        let first_group = versions.clone().map(|versions| {
            let configuration = configuration.clone();
            let boot_id = identity.boot_id.clone();
            tokio::task::spawn_blocking(move || {
                let launcher = crate::egress::UnitLauncher::new(
                    configuration.clone(),
                    crate::egress::SystemdRun,
                );
                crate::egress::first_group(&configuration, &boot_id, &versions, Arc::new(launcher))
            })
        });

        progress.enter("probe the host capabilities");
        let qualified = {
            let configuration = configuration.clone();
            tokio::task::spawn_blocking(move || qualify(B::KIND, &configuration))
                .await
                .map_err(|error| DaemonError::refused(format!("the probes ended: {error}")))??
        };
        // A template's overlay images are pmem devices mounted with DAX where the node decided
        // `lower_dax`: the VMM attaches pmem and the node holds each image decoded.
        settings.lower_dax = qualified.capabilities.is_enabled(HostCapability::LowerDax);
        tracing::info!("{}", memory_settings(&configuration, settings.lower_dax));

        progress.enter("read the credentials, resolve the instance, load the owner lease key");
        let node_id = NodeId::parse(if node.node_id.is_empty() {
            "node1"
        } else {
            &node.node_id
        })
        .map_err(boxed("read node.node_id"))?;
        let key = agentrun_node::load_or_create_owner_key(&settings.system_dir)
            .map_err(boxed("load the owner lease key"))?;
        let auth = &configuration.auth;
        let mut credentials = Credentials::new();
        if let Some(token) = read_token(auth.control_token_file.as_ref())? {
            credentials = credentials.with_control_token(&token);
        }
        if let Some(token) = read_token(auth.admin_token_file.as_ref())? {
            credentials = credentials.with_admin_token(&token);
        }
        // A standalone node serves its tenants on its public API, each by its bearer.
        for tenant in configuration.tenants() {
            let token = tenant_token(&tenant.token)?;
            credentials = credentials.with_tenant(tenant.id, &token);
        }
        let tickets = ticket_issuer(&configuration)?;

        progress.enter("claim the node's marks and install the native policy table");
        let native_host = {
            let (configuration, node_id) = (configuration.clone(), node_id.clone());
            let marks = settings.native_marks;
            // It waits for the start of another node of this host, and for the kernel.
            tokio::task::spawn_blocking(move || {
                let host = crate::native::NativeHost::claim(&configuration, &node_id, marks)?;
                if host.is_some() {
                    // Said and not set: a host's settings are the setup's, and a node with few
                    // guests loses nothing by them.
                    let state = crate::setup::HostState::of_this_host();
                    let unmet = crate::setup::unmet(&configuration, &state);
                    for line in &unmet {
                        tracing::warn!("{line}");
                    }
                }
                Ok::<_, DaemonError>(host)
            })
            .await
            .map_err(|error| DaemonError::refused(format!("the claim ended: {error}")))??
        };

        progress.enter("prepare the VMM driver");
        {
            let configuration = configuration.clone();
            let boot = identity.boot_id.clone();
            let was_reset = store.open_report().was_reset;
            // The first start after a reset reads the tools pool, which takes as long as its bytes.
            tokio::task::spawn_blocking(move || {
                crate::boot_stores::claim(&configuration, &boot, was_reset)
            })
            .await
            .map_err(|error| DaemonError::refused(format!("the stores' claim ended: {error}")))??;
        }
        if let Some(mut kit) = settings.guest.take() {
            let data_dir = data_dir.clone();
            let held = tokio::task::spawn_blocking(move || {
                kit.hold_in_pool(&data_dir)
                    .map_err(boxed("hold the node's tools drives"))?;
                Ok::<_, DaemonError>(kit)
            });
            settings.guest = Some(held.await.map_err(|error| {
                DaemonError::refused(format!(
                    "the hold of the node's tools drives ended: {error}"
                ))
            })??);
        }
        if real {
            // A VMM's ruleset grants a store only where it exists at the VMM's spawn, and a
            // stocked VMM is spawned before the node first fills one.
            for dir in crate::backend::vmm_store_dirs(&configuration) {
                std::fs::create_dir_all(&dir)
                    .map_err(|error| DaemonError::io("create", &dir, error))?;
            }
        }
        let driver = B::compose(&BackendInputs {
            configuration: &configuration,
            owner_key: key.clone(),
            runtime: tokio::runtime::Handle::current(),
            capabilities: &qualified.capabilities,
            host: qualified.host.as_ref(),
            netns: qualified.netns.clone(),
        })?;
        // The proofs that boot a VM (Firecracker's and Cloud Hypervisor's): each answers
        // before the node serves.
        if B::KIND != BackendKind::Simulated {
            tokio::task::block_in_place(|| driver.run_start_proofs(&configuration));
        }

        progress.enter("build the engine and the mount plane");
        let node_identity = NodeIdentity::establish(&store, node_id, identity.instance, key)
            .map_err(boxed("establish the node's identity"))?;
        let guest: Arc<dyn GuestAgent> = Arc::new(LinkedGuest::new(
            tokio::runtime::Handle::current(),
            LinkConfig::default(),
        ));
        // The remote process is judged by its watch's beats: while it is hung or down, the
        // starts' exchanges with it are refused at once.
        let remote_socket = node.run_dir.join("remote.sock");
        let health = RemoteHealth::watch(RemoteChannel::new(&remote_socket)).map_err(|error| {
            DaemonError::io("start the remote process's watch", &remote_socket, error)
        })?;
        // A published closure the node does not hold whole stands on the remote process's
        // devices, each backing opened by this control incarnation.
        let backings = RemoteBackings::new(
            RemoteChannel::new(&remote_socket).with_health(Arc::clone(&health)),
            &settings.system_dir,
            node_identity.process_epoch().to_string(),
        );
        // A restore maps a pmem image the node does not hold decoded from the remote process's
        // device of it only where the VMM maps a served device as pmem: a Firecracker node
        // proves it at its start.
        settings.served_pmem_images =
            match agentrun_vmm_driver::Driver::capabilities(&driver).pmem_over_served_device {
                agentrun_vmm_ir::Support::Yes => true,
                agentrun_vmm_ir::Support::AfterProof => qualified
                    .capabilities
                    .is_enabled(HostCapability::FirecrackerPmemDevice),
                agentrun_vmm_ir::Support::No => false,
            };
        let mut local = LocalSettings::new(
            &data_dir,
            settings.system_dir.join("templates"),
            B::MEMORY_FILE,
        );
        local.layered_memory = B::LAYERED_MEMORY;
        local.served_pmem_images = settings.served_pmem_images;
        local.data_dirs = settings.data_dirs.clone();
        apply_disk_settings(&mut local, &configuration)
            .map_err(|error| DaemonError::component("read [local_cow]", BoxError::new(error)))?;
        let pager = match agentrun_vmm_driver::Driver::capabilities(&driver).restore_pager {
            agentrun_vmm_ir::Support::Yes => true,
            agentrun_vmm_ir::Support::AfterProof => {
                (qualified.capabilities).is_enabled(HostCapability::Userfaultfd)
            }
            agentrun_vmm_ir::Support::No => false,
        };
        local.served_memory = memory_open(&configuration, pager);
        local.probe_file_systems = real;
        let assembly: Arc<dyn StartAssembly> = Arc::new(
            LocalAssembly::open(local)
                .map_err(|error| DaemonError::component("open the local assembly", error))?
                .with_backings(Arc::new(backings)),
        );
        let net = Arc::new(
            NetPlane::new(&settings.system_dir, Arc::new(NoLink))
                .of_guests(settings.guest_profile()),
        );
        net.seed(&store.live_rows());
        store.observe(Arc::clone(&net) as Arc<dyn RowObserver>);
        let remote = RemoteChannel::new(&remote_socket).with_health(Arc::clone(&health));
        let identity_files = configuration.tls.as_ref().map(|tls| IdentityFiles {
            certificate: tls.cert_file.clone(),
            key: tls.key_file.clone(),
            ca: tls.ca_file.clone(),
        });
        let hop_identity = identity_files
            .as_ref()
            .map(HopIdentity::load)
            .transpose()
            .map_err(boxed("load the node's TLS identity"))?;
        let topology = Arc::new(SlotTopology::new(
            &configuration,
            node_identity.node_id().clone(),
            Arc::clone(&net),
        ));
        // Every native start binds its network in the node's policy catalog, which resolves
        // each admission's effective digest for the policy table and the egress workers.
        let policies = crate::cell::open_policies(&configuration);
        let native = native_host
            .map(|host| {
                let policies: Arc<dyn crate::native::PolicySource> = match &policies {
                    Some(catalog) => {
                        catalog.set_deny_set(host.deny_set_digest());
                        catalog.set_server_check(host.server_check());
                        catalog.set_audits(configuration.network.audit.file.is_some());
                        crate::cell::restate_policies(catalog, &store);
                        Arc::new(crate::native::CatalogPolicies::new(catalog.clone()))
                    }
                    None => Arc::new(crate::native::NoPolicies),
                };
                crate::native::NativeNetwork::compose(
                    host,
                    Arc::clone(&net),
                    Arc::clone(&topology),
                    policies,
                    &agentrun_node::standing_bindings(&store),
                    &agentrun_node::standing_slots(&store),
                    &node.run_dir,
                )
            })
            .transpose()?;
        if let Some(native) = &native {
            // The export images the egress workers serve are the engine's held toolkit images.
            native.feeds().serve_images_from(settings.toolkits_dir());
            store.observe(Arc::clone(native) as Arc<dyn RowObserver>);
            native.start()?;
        }
        // The archive calls build their bodies through the node's interfaces, which exist once
        // the engine does.
        let interfaces: Arc<OnceLock<agentrun_node_api::WeakNodeApi<B>>> =
            Arc::new(OnceLock::new());
        // One client of the cell, which the archive calls and the control-plane link share.
        let cell = crate::cell::cell_client(&configuration)?.map(|client| {
            // One registration the archive calls, a start's policy sync and the control-plane
            // link all report a lost registration to.
            if client.registration().is_some() {
                client
            } else {
                client.with_registration(Arc::new(crate::cell::Registration::default()))
            }
        });
        let archives =
            cell_archives::<B>(cell.clone(), &settings.system_dir, Arc::clone(&interfaces));
        let versions_cell =
            crate::version_calls::cell_versions(cell.as_ref(), settings.durable_origin.as_deref());
        let mounts = Arc::new(crate::mounts::NodeMounts::compose(
            &configuration,
            &driver,
            &data_dir,
            &settings,
        )?);
        // The node encodes a running handoff's rounds into its own publication store.
        let rounds = RoundEncoder::of(&settings);
        let rounds_dir = settings.snapshots_dir();
        let published_store = settings.data_dir.join("published");
        let disk = driver.disk_meter();
        // A jailed pooled VMM process is born holding a ready slot's TAP queue.
        if let Some(native) = &native {
            driver.set_slot_source(native.slot_source());
        }
        let mut parts = EngineParts::new(settings, store, driver, node_identity, guest, assembly);
        parts.disk = disk;
        parts.cpu_catalog = cpu_catalog;
        // The host's memory as it stands now: the first admission reads no placeholder.
        if let Some(reading) = agentrun_node::read_host_memory(None) {
            parts.memory = reading;
        }
        parts.network = match &native {
            Some(native) => Arc::clone(native) as _,
            None => Arc::clone(&net) as _,
        };
        parts.mounts = mounts.engine_plane();
        parts.sessions = Arc::clone(&net) as _;
        parts.remote = Arc::new(remote.clone());
        parts.version_origin = Arc::new(remote.clone());
        // A start of a published checkpoint the node does not hold reads its root through the
        // remote process; one only peers hold, from what its hold imported into the store.
        let published =
            Arc::new(PublishedReader::new(Arc::new(remote.clone())).with_store(published_store));
        let object_checks = agentrun_node_api::objects::ObjectChecks::new(
            Arc::clone(&published),
            crate::cell::origins_of(&configuration),
        );
        parts.publication = Arc::new(RemotePublication::new(remote).with_rounds(rounds));
        if let Some(archives) = archives {
            parts.archives = archives;
        }
        if let Some(cell) = versions_cell {
            parts.version_cell = cell;
        }
        if let Some(client) = &cell {
            let index = crate::version_calls::CellIndex::new(
                client.clone(),
                tokio::runtime::Handle::current(),
            );
            parts.version_index = Arc::new(index);
        }
        parts.policies.clone_from(&policies);
        parts.progress = Arc::clone(&marks);
        let engine = Engine::new(parts).map_err(boxed("build the engine"))?;
        RoundEncoder::report_holes(&rounds_dir);
        mounts.bind(&engine)?;

        verdict
            .set(Box::new({
                let engine = engine.clone();
                move || {
                    if let Some(stall) = engine.stalled() {
                        tracing::error!(%stall, "the control process hangs");
                        return false;
                    }
                    engine.is_alive()
                }
            }))
            .map_err(|_| DaemonError::refused("the watchdog's verdict was set twice"))?;

        progress.enter("prepare the first egress worker group");
        // A node takes no networked create before an egress worker group of its active version
        // has a place: the supervisor is attached with one, before the node is ready.
        let egress = match first_group {
            Some(preparing) => {
                let waited = std::time::Instant::now();
                let (supervisor, _) = preparing.await.map_err(|error| {
                    DaemonError::refused(format!(
                        "the first egress worker group's preparation ended: {error}"
                    ))
                })??;
                tracing::info!(
                    waited_ms = u64::try_from(waited.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "the start waited for the first egress worker group"
                );
                Some(Arc::new(supervisor))
            }
            None => None,
        };
        if let (Some(native), Some(supervisor)) = (&native, &egress) {
            native.attach_supervisor(Arc::clone(supervisor));
            // The group's feed is dialled now, not at the next maintenance pass.
            native.feeds().maintain();
        }

        progress.enter("bind the control listener and send READY=1");
        let mut api_settings = NodeApiSettings {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            data_plane_address: data_plane_address(&configuration),
            domain_id: node.placement_domain.clone(),
            host: api_host_facts(real),
            beat_interval: Duration::from_secs(node.heartbeat_interval_secs.max(1)),
            placement: placement_bounds(node.placement_workers(cpus).into(), &node.placement),
            native_network: configuration.network.native.enabled,
            ..NodeApiSettings::default()
        };
        set_default_network(&mut api_settings, &configuration)?;
        crate::cell::fill_settings(&mut api_settings, &configuration, &mounts, policies.clone());
        let peer_endpoint = api_settings.peer_endpoint.clone();
        // What the node's network reaches is known before the node is a target.
        let probe = Arc::new(crate::probes::NetworkProbe::default());
        if configuration.network.native.enabled {
            probe.look(&configuration.network.probes).await;
            api_settings.network_reach = Some(Arc::clone(&probe) as Arc<dyn NetworkReach>);
        }
        if let (Some(catalog), Some(client)) = (&policies, &cell)
            && let Some(registration) = client.registration().cloned()
        {
            api_settings.policy_sync = Some(Arc::new(crate::cell::CellPolicySync::new(
                catalog.clone(),
                client.clone(),
                registration,
            )));
        }
        // Publications and toolkit builds: a node launched by absolute path runs them as
        // confined children of its own binary, under its artifact root.
        if let Some((program, toolkits)) = confined_work(
            &configuration,
            std::env::args_os().next().map(PathBuf::from),
        ) {
            let held = child_hold(B::KIND, &qualified.netns)?;
            let network = &configuration.network;
            let deny = agentrun_net::deny_set_from_files(
                network.internal_allow_file.as_deref(),
                network.deny_always_file.as_deref(),
                &network.nat64,
            )
            .map_err(boxed("read the node's deny lists"))?;
            let deny = Arc::new(deny);
            let child = |heap_mib| crate::toolkit_builds::ChildCommand {
                program: program.clone(),
                confinement: crate::command::Confinement {
                    held: held.clone(),
                    heap_mib,
                },
            };
            api_settings.publications = Some(agentrun_node_api::publish::Publications::new(
                Arc::new(crate::publish_tools::DaemonPublishTools {
                    child: child(1024),
                    remote: Some(RemoteChannel::new(node.run_dir.join("remote.sock"))),
                }),
            ));
            let store = crate::cell::origins_of(&configuration)
                .into_iter()
                .next()
                .map(|origin_id| crate::toolkit_builds::ImageStore {
                    origin_id,
                    remote: RemoteChannel::new(node.run_dir.join("remote.sock")),
                });
            // An image that is stored nowhere is no use to a cell.
            if store.is_some() {
                let builds = agentrun_domain::NodeCapability::ToolkitBuild.to_string();
                api_settings.capabilities.push(builds);
            }
            api_settings.toolkit_builds = Some(agentrun_node_api::toolkits::ToolkitBuilds::new(
                Arc::new(crate::toolkit_builds::DaemonToolkitBuilder {
                    fetch: Arc::new(crate::toolkit_builds::HttpSourceFetch::new(deny)),
                    child: child(512),
                    toolkits,
                    store,
                }),
            ));
        }
        api_settings.object_checks = Some(Arc::new(object_checks));
        api_settings.resolver = Some(Arc::new(PublishedResolver::new(published).with_node(
            &api_settings.agent_wires,
            &api_settings.cpu_template,
            engine.restore_format(),
        )));
        tracing::info!(agent_wires = %api_settings.agent_wires.join(","), "the guest agent wires the node speaks");
        let api = NodeApi::new(engine.clone(), api_settings, credentials, tickets)
            .map_err(boxed("build the node's interfaces"))?;
        let _ = interfaces.set(api.downgrade());
        let Some(Listen::Tcp(listen)) = configuration.api.listen.clone() else {
            return Err(DaemonError::refused(
                "this build listens on a TCP control address",
            ));
        };
        let draining = CancellationToken::new();
        let control_listener = control_listener(
            kept_control,
            listen,
            configuration.api.transport,
            hop_identity.clone(),
            &manager,
        )?;
        let control = control_listener.local_addr();
        let mut servers = vec![spawn_server(
            control_listener,
            api.control_router(Some(control_metrics::<B>())),
            &draining,
            "control",
        )];
        let exporter = Exporter::start(&REGISTRY, metrics_export(&configuration))
            .map_err(boxed("start the metrics export"))?;
        let mut facts = None;
        if let Some(fact_listen) = node.fact_listen {
            let fact_listener = bind(fact_listen, node.fact_transport, hop_identity).await?;
            facts = Some(fact_listener.local_addr());
            servers.push(spawn_server(
                fact_listener,
                api.fact_router(),
                &draining,
                "fact",
            ));
        }
        tokio::spawn(agentrun_tls::keep_identities(
            draining.clone().cancelled_owned(),
        ));
        manager.ready(&format!("serves on {control}; taking inventory"));

        progress.enter("take inventory");
        let recovering = engine.clone();
        let told = Arc::clone(&manager);
        let templates = configuration.template.clone();
        // Inventory, then the mount sessions' reconciliation, then the settling phase; then
        // the node file's templates are registered (a held one answers at once), beside the serving.
        engine.expect_configured(&templates);
        let settling = native.clone();
        let recovery = tokio::task::spawn_blocking(move || match mounts.start(&recovering) {
            Ok((inventory, settled)) => {
                // Every admission the node holds is restated: what an egress worker serves
                // beyond them goes now, not before.
                if let Some(native) = &settling {
                    native.feeds().settle();
                }
                tracing::info!(?inventory, ?settled, "the node serves");
                let held = recovering.register_configured(&templates);
                if !templates.artifacts.is_empty() {
                    tracing::info!(
                        held,
                        configured = templates.artifacts.len(),
                        "the node file's templates are registered"
                    );
                }
                told.status("serving");
                Ok(())
            }
            // What waits only for a call to succeed waited for it: another process may do better
            // with what is left, and the service manager's restart count shows it.
            Err(error) => {
                tracing::error!(%error, "recovery failed");
                Err(boxed("recover the node")(error))
            }
        });
        tokio::spawn(tell_recovery(engine.clone(), Arc::clone(&manager)));

        progress.enter("start the link to the network process");
        crate::native::spawn_link(
            Arc::clone(&net),
            crate::net::channel_socket(&node.run_dir),
            agentrun_node::answer_wakes(engine.clone(), tokio::runtime::Handle::current()),
            configuration.network.native.net_uid,
            draining.clone(),
        )
        .map_err(|error| DaemonError::io("start the link to", &node.run_dir, error))?;

        progress.enter("start the control-plane client and the placement owners");
        // A managed node keeps its remote process's view of the cell's range members.
        if let Some(client) = &cell {
            let drained = engine.clone();
            tokio::spawn(crate::cell::keep_members(
                client.clone(),
                peer_endpoint.clone(),
                move || crate::cell::provider_policy(&drained),
                node.run_dir.join("remote.range-members.json"),
                draining.clone(),
            ));
        }
        crate::cell::start_link(&configuration, &api, control, facts, &draining, cell)?;
        // A standalone node keeps what its starts bind; a managed node's policy loop does.
        if let (false, Some(catalog)) = (configuration.node.managed, policies) {
            tokio::spawn(crate::cell::keep_policies(catalog, draining.clone()));
        }

        progress.enter("start the background loops");
        let background = engine
            .start_background()
            .map_err(boxed("start the background loops"))?;
        // The keepers judge the remote process's backings every second.
        let retried = api.clone();
        tokio::spawn(crate::keepers::keep(
            crate::keepers::BackingKeepers::new(
                RemoteChannel::new(node.run_dir.join("remote.sock"))
                    .with_health(Arc::clone(&health)),
                agentrun_remote::keeper::KeeperSettings {
                    worker_stall: Duration::from_secs(
                        configuration.remote_block.device.worker_stall_secs,
                    ),
                    guest_read_deadline: Duration::from_secs(
                        configuration.remote_read.guest_read_deadline_secs,
                    ),
                },
            ),
            engine.clone(),
            move || retried.remote_serves(),
            draining.clone(),
        ));
        if configuration.network.native.enabled {
            tokio::spawn(probe.keep(configuration.network.probes, draining.clone()));
        }
        progress.finish();
        // The other spare groups, and a version offered later, are prepared off the start's path.
        if let (Some(supervisor), Some(versions)) = (&egress, &versions) {
            // Apart: a stop the service manager does not answer holds no spare group back.
            let passes: [fn(&EgressSupervisor, &Versions); 2] = [
                |supervisor, versions| {
                    versions.look(supervisor, std::time::Instant::now());
                    supervisor.prepare_all();
                },
                |supervisor, versions| versions.tend(supervisor, std::time::Instant::now()),
            ];
            for pass in passes {
                tokio::spawn(each_second_over_workers(
                    Arc::clone(supervisor),
                    Arc::clone(versions),
                    draining.clone(),
                    pass,
                ));
            }
            if let Some(files) = AuditFiles::of(&configuration.network.audit) {
                tokio::spawn(files.keep(Arc::clone(supervisor), draining.clone()));
            }
        }
        Ok(ControlProcess {
            engine,
            api,
            control,
            facts,
            servers,
            draining,
            stop_drain: Duration::from_secs(configuration.node.stop_drain_secs),
            background: Some(background),
            recovery: Some(recovery),
            net,
            topology,
            egress,
            native,
            manager,
            watchdog: feeding.disarm(),
            exporter: Some(exporter),
        })
    }

    /// The engine.
    pub fn engine(&self) -> &Engine<B> {
        &self.engine
    }

    /// The node's interfaces.
    pub fn api(&self) -> &NodeApi<B> {
        &self.api
    }

    /// The control listener's address.
    pub fn control_addr(&self) -> SocketAddr {
        self.control
    }

    /// The fact listener's address, where one listens.
    pub fn fact_addr(&self) -> Option<SocketAddr> {
        self.facts
    }

    /// The network plane: the routes the node states to the network process.
    pub fn net(&self) -> &Arc<NetPlane> {
        &self.net
    }

    /// The topology, which tells the network plane each slot bound to a run.
    pub fn topology(&self) -> &Arc<SlotTopology> {
        &self.topology
    }

    /// The egress worker supervisor of a node with native networking.
    pub fn egress(&self) -> Option<&Arc<EgressSupervisor>> {
        self.egress.as_ref()
    }

    /// Waits for recovery to end.
    pub async fn recovered(&mut self) {
        if let Some(recovery) = self.recovery.take() {
            let _ = recovery.await;
        }
    }

    /// Waits for a recovery that fails for good, and answers why. The node would run on with no
    /// sandbox reachable: the process is to end. It never returns where the node serves.
    pub async fn recovery_failed(&mut self) -> DaemonError {
        let failed = match self.recovery.as_mut() {
            Some(recovery) => recovery.await,
            None => std::future::pending().await,
        };
        self.recovery = None;
        match failed {
            Ok(Ok(())) => std::future::pending().await,
            Ok(Err(error)) => error,
            Err(error) => DaemonError::refused(format!("the recovery ended: {error}")),
        }
    }

    /// Stops: `STOPPING=1`; the listeners stop accepting and the exchanges in flight get
    /// `node.stop_drain_secs`; the background loops stop; the engine halts; the metrics are
    /// written to the exit snapshot. The VMMs run on and the next start adopts them.
    pub async fn stop(mut self) {
        self.manager.stopping("draining");
        self.draining.cancel();
        let deadline = tokio::time::Instant::now() + self.stop_drain;
        for mut server in self.servers.drain(..) {
            if tokio::time::timeout_at(deadline, &mut server)
                .await
                .is_err()
            {
                server.abort();
            }
        }
        self.watchdog.cancel();
        // One that waits for a call to tell something gives up; the next start takes it again.
        self.engine.stop_recovery();
        self.recovered().await;
        if let Some(background) = self.background.take() {
            let _ = tokio::task::spawn_blocking(move || background.stop()).await;
        }
        // The starts still in flight are cancelled, and the stop waits, for what is left of
        // its drain and at least a second, until every lane's calls return: a call still
        // running when the runtime shuts down would find its timers gone.
        let remaining = deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .max(Duration::from_secs(1));
        let until = std::time::Instant::now() + remaining;
        let engine = self.engine.clone();
        match tokio::task::spawn_blocking(move || engine.halt_and_drain(until)).await {
            Ok(0) => {}
            Ok(busy) => {
                tracing::warn!(busy, "engine calls still run as the process stops");
            }
            Err(error) => {
                tracing::warn!(%error, "the engine's drain did not run; it halts at once");
                self.engine.halt();
            }
        }
        // No start runs now. The network gives out no slot any more, then the stocked VMM processes
        // end and give theirs back, and what is left is recorded: the next start finds every
        // recorded TAP free.
        let (native, engine) = (self.native.take(), self.engine.clone());
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(native) = &native {
                native.close();
            }
            engine.end_process_stock();
            if let Some(native) = &native {
                native.record();
            }
        })
        .await;
        let exporter = self.exporter.take();
        let engine = self.engine.clone();
        let _ = tokio::task::spawn_blocking(move || {
            engine.note_state();
            agentrun_telemetry::finish_export(exporter);
        })
        .await;
    }
}

/// Runs the control process of backend `B` until `stop`.
pub async fn serve<B: Backend>(
    configuration: NodeConfiguration,
    manager: Arc<Manager>,
    stop: CancellationToken,
) -> Result<()> {
    let process = ControlProcess::<B>::start(configuration, manager).await?;
    tracing::info!(
        backend = B::KIND.as_str(),
        control = %process.control_addr(),
        "agentrund serves"
    );
    run(process, stop).await
}

/// Runs `process` until `stop` or until its recovery fails for good, and stops it.
async fn run<B: Backend>(mut process: ControlProcess<B>, stop: CancellationToken) -> Result<()> {
    let failed = tokio::select! {
        () = stop.cancelled() => None,
        error = process.recovery_failed() => Some(error),
    };
    process.stop().await;
    failed.map_or(Ok(()), Err)
}

/// Tells the service manager what a recovery waits for, until the node serves.
async fn tell_recovery<B: Backend>(engine: Engine<B>, manager: Arc<Manager>) {
    let mut told = None;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    while engine.is_alive() && engine.phase() != agentrun_node::Phase::Serving {
        tick.tick().await;
        let at = engine.progress().at(agentrun_node::progress::RECOVERY);
        if at != told
            && let Some(at) = &at
        {
            manager.status(&format!("recovery: {at}"));
        }
        told = at;
    }
}

#[cfg(test)]
#[path = "control.test.rs"]
mod tests;
