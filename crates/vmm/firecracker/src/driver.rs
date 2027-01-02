//! The Firecracker driver: the driver interface over the Firecracker API, a [`VmmHost`] and the
//! node's chains.
//!
//! Every failure carries its disposition, classified where it happens:
//!
//! | Failure | Disposition |
//! |---|---|
//! | A preflight, a network hand-off or a validation refuses | `not_applied` (`unsupported`), nothing started |
//! | A process cannot be taken or spawned | `not_applied`, retryable |
//! | The leaf's `memory.max` cannot be written, or a request fails during a boot or a load | the process is killed and its run directory removed: `not_applied`; `gone` if the directory stays; `indeterminate` if the process survives |
//! | A pause request fails | `GET /` reads the state: paused is done, running is `still_running`, anything else `indeterminate` |
//! | A snapshot fails after the pause | the VM is resumed: `still_running`; `indeterminate` if the resume fails |
//! | A pause's disk seal fails because the VMM died | none: the node seals each writer left itself and the capture stands |
//! | A kill whose process survives `SIGKILL` for 2 s | `still_running`; the handle comes back |
//! | `SIGKILL` cannot be sent on a checkpoint | the VMM is moved off each writer the snapshot sealed: `still_running`; `indeterminate` where a move fails |
//! | A resize refused before the cap moves | `not_applied`; after it moved, `indeterminate` |

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, ObjectDigest, OperationId};
use agentrun_vmm_driver::advice::NormalAdvice;
use agentrun_vmm_driver::cpu_template::{
    CpuTemplate, CpuTemplateCatalog, CpuTemplateSet, derived_set, qualify,
};
use agentrun_vmm_driver::data_runs::DataRunCache;
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, check_adoption, classify, scan_run_dirs,
    write_owner_manifest,
};
use agentrun_vmm_driver::jail::cgroup::owed_share;
use agentrun_vmm_driver::jail::device_nodes::{alias_as_node, served_aliases};
use agentrun_vmm_driver::jail::priority::Priority;
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, VMS_DIR, VSOCK_SOCKET};
use agentrun_vmm_driver::slow_steps::{SlowSteps, Step, StepSubject};
use agentrun_vmm_driver::unfinished::remove_own_dir;
use agentrun_vmm_driver::validate::{check_description, check_restore};
use agentrun_vmm_driver::vmm_log::{VMM_LOG_FILE, warn_tail};
use agentrun_vmm_driver::{
    BalloonRequest, Capture, CaptureForm, CaptureRequest, CreateRequest, Driver, DriverError,
    Ended, ExitStatus, ExitWatch, GivenBack, HandleBack, MemorySource, PagedVmm, ProbeLine,
    ProbeReport, ResizeRequest, Resized, RestoreRequest, Result, RootCut, Round, RoundRequest,
    ShedRequest, SnapshotDescription, StartRequest, StartStep, StepLaps, StockDepth, UsageRead,
    VmShape,
};
use agentrun_vmm_ir::{
    CapabilityMatrix, HostPath, HostProofs, MemoryState, OwnerManifest, RestoreFormatKey,
    VmDescription, WrittenPages,
};
use parking_lot::Mutex;

use crate::api::model::{InstanceInfo, ReadAdvice, VmRunState};
use crate::api::{ApiCall, ApiClient, ApiConnection};
use crate::config::FirecrackerConfig;
use crate::error::FirecrackerError;
use crate::layers::MemoryLayer;
use crate::manifest::CheckpointManifest;
use crate::plan::{
    self, BootInputs, DriveOptions, LoadMemory, RESTORE_MEMORY, RESTORE_MEMORY_DEVICE,
    RESTORE_PAGER, RESTORE_STATE, RestoreInputs,
};
use crate::process::{LaunchRequest, Launched, VmmHost, VmmProcess};
use crate::rounds::{LentSet, Rounds, read_journal};
use crate::vm::{FirecrackerVm, Phase, VmInner, VmState};

/// The owner manifest schema the Firecracker driver writes.
pub const OWNER_MANIFEST_VERSION: u32 = 1;
/// The sockets the VMM makes in `vmm/` that the node moves, with its log, into the run directory
/// before the guest runs.
pub const MOVED_SOCKETS: [&str; 2] = [API_SOCKET, VSOCK_SOCKET];

/// The Firecracker driver.
#[derive(Debug)]
pub struct FirecrackerDriver {
    pub(crate) config: FirecrackerConfig,
    pub(crate) host: Arc<dyn VmmHost>,
    matrix: CapabilityMatrix,
    format_key: RestoreFormatKey,
    templates: RwLock<CpuTemplateSet>,
    template_bodies: RwLock<HashMap<ObjectDigest, serde_json::Value>>,
    data_runs: DataRunCache,
    unanswered: Arc<AtomicU32>,
    /// The unanswered restores mapping each memory device.
    bursts: agentrun_vmm_driver::device_burst::DeviceBursts,
    /// The read-ahead of the flat memory images restores map.
    read_ahead: agentrun_vmm_driver::read_ahead::ReadAhead,
    /// The VMMs of restore bursts still to be told to read normally.
    normal: Arc<NormalAdvice<ApiClient>>,
    slow: SlowSteps,
    /// The proofs the node gave: the start's capabilities, then what its start-up proofs found.
    proofs: RwLock<HostProofs>,
    /// The processes starts took before laying out their disks, until their `create` or
    /// `restore` claims them or they are given back.
    taken: Mutex<HashMap<BackendId, Launched>>,
}

impl Drop for FirecrackerDriver {
    fn drop(&mut self) {
        self.normal.stop();
    }
}

/// A failure of the driver's own step, classified.
pub(crate) fn backend(
    operation: &'static str,
    disposition: Disposition,
    error: FirecrackerError,
) -> DriverError {
    error.into_driver(operation, disposition)
}

/// A host call that failed, classified.
pub(crate) fn host_error(
    operation: &'static str,
    disposition: Disposition,
    what: &str,
    error: io::Error,
) -> DriverError {
    backend(
        operation,
        disposition,
        FirecrackerError::host(what.to_string(), error),
    )
}

/// The data extents of a load's base file, for the driver crate's cache of data runs.
pub(crate) fn find_extents(file: &std::fs::File, size: u64) -> Option<Vec<std::ops::Range<u64>>> {
    agentrun_block_sys::DataExtents::collect(file, 0..size).ok()
}

/// The chain directory of a VM's writable disks: the directory of the first writable drive
/// whose file is a regular one.
pub(crate) fn chain_dir(description: &VmDescription) -> Option<PathBuf> {
    description
        .layout()
        .drives()
        .iter()
        .filter(|slot| !slot.read_only)
        .find_map(|slot| {
            let file = fs::canonicalize(slot.path.as_path()).ok()?;
            fs::metadata(&file)
                .is_ok_and(|meta| meta.is_file())
                .then(|| file.parent().map(Path::to_path_buf))
                .flatten()
        })
}

impl FirecrackerDriver {
    /// A driver of these settings over a host.
    pub fn new(config: FirecrackerConfig, host: Arc<dyn VmmHost>) -> Result<Self> {
        config.check().map_err(|error| {
            DriverError::unsupported("the Firecracker driver", error.to_string())
        })?;
        let (major, minor) = config.facts.state_format;
        let format_key =
            RestoreFormatKey::firecracker(config.features.io_engine, config.kvm_abi, major, minor)
                .and_then(|key| key.of_guests(config.guest_mark.as_deref()))
                .map_err(|error| {
                    DriverError::unsupported("the Firecracker driver", error.to_string())
                })?;
        let unanswered = Arc::new(AtomicU32::new(0));
        let normal = {
            let (unanswered, threshold) = (Arc::clone(&unanswered), config.burst_restores_at);
            let bound = config.timeouts.control;
            NormalAdvice::new(
                "fc-read-advice",
                Box::new(move || threshold > 0 && unanswered.load(Ordering::Relaxed) >= threshold),
                Box::new(move |backend_id, api: &ApiClient| {
                    let call = ApiCall::MemoryReadAdvice(crate::api::model::MemoryReadAdvice {
                        advice: ReadAdvice::Normal,
                    });
                    let told = api.call(&call, &[], bound);
                    if let Err(error) = &told {
                        tracing::debug!(%backend_id, %error, "a VMM was not told to read normally");
                    }
                    told.is_ok()
                }),
                Box::new(|| crate::burst::METRICS.advice_failed()),
            )
        };
        Ok(FirecrackerDriver {
            matrix: CapabilityMatrix::firecracker(config.features.io_engine),
            templates: RwLock::new(derived_set(&config.host_cpu_identity)),
            template_bodies: RwLock::new(HashMap::new()),
            format_key,
            data_runs: DataRunCache::new(find_extents),
            unanswered,
            bursts: agentrun_vmm_driver::device_burst::DeviceBursts::new(),
            read_ahead: agentrun_vmm_driver::read_ahead::ReadAhead::new(config.burst_restores_at),
            slow: SlowSteps::new(),
            proofs: RwLock::new(config.features.proofs),
            taken: Mutex::new(HashMap::new()),
            normal,
            config,
            host,
        })
    }

    /// The settings.
    pub fn config(&self) -> &FirecrackerConfig {
        &self.config
    }

    /// The proofs each VM is checked against.
    pub fn proofs(&self) -> HostProofs {
        self.proofs
            .read()
            .map_or(self.config.features.proofs, |proofs| *proofs)
    }

    /// Records what the start-up vCPU cgroup proof found: a resizable VM starts only where it
    /// proved.
    pub fn set_vcpu_cgroup_proved(&self, proved: bool) {
        if let Ok(mut proofs) = self.proofs.write() {
            proofs.vcpu_cgroup = proved;
        }
    }

    /// Records what the start-up memory device proof found: a restore whose memory is a served
    /// device starts only where it proved.
    pub fn set_memory_device_proved(&self, proved: bool) {
        if let Ok(mut proofs) = self.proofs.write() {
            proofs.memory_device = proved;
        }
    }

    /// Records what the start-up memory hotplug proofs found: a VM whose memory grows starts
    /// only where a step plugged, and one whose memory shrinks only where it unplugged too.
    pub fn set_memory_hotplug_proved(&self, grow: bool, shrink: bool) {
        if let Ok(mut proofs) = self.proofs.write() {
            proofs.memory_grow = grow;
            proofs.memory_shrink = grow && shrink;
        }
    }

    /// The process a start runs its VM in: the one it took before its disks were laid out,
    /// else one launched now with its TAP queues and its writers' chain directory. A process
    /// with a directory of its own in each delta root keeps the one its VM is laid out in (the
    /// first where the VM has no writer) and the others go; a VM laid out in none of them is
    /// refused, and the process ends.
    fn start_process(
        &self,
        start: &StartRequest<'_>,
        description: &VmDescription,
    ) -> std::result::Result<Launched, DriverError> {
        let mut launched = match start.process {
            Some(backend_id) => self.taken.lock().remove(&backend_id).ok_or_else(|| {
                DriverError::failed(
                    "start",
                    Disposition::NotApplied,
                    format!("the start's process {backend_id} was not taken"),
                )
            })?,
            None => self.host.launch(LaunchRequest {
                shape: agentrun_vmm_ir::JailShape::of(description),
                tap_queues: network_fds(start),
                chain_dir: chain_dir(description),
                deadline: start.deadline,
            })?,
        };
        if launched.own_dirs.is_empty() {
            return Ok(launched);
        }
        let Some(kept) =
            crate::host::kept_own_dir(&launched.own_dirs, chain_dir(description).as_deref())
        else {
            let backend_id = launched.backend_id;
            self.end_unused(launched);
            return Err(DriverError::failed(
                "start",
                Disposition::NotApplied,
                format!("the VM is not laid out in a directory of its process {backend_id}"),
            ));
        };
        let kept = launched.own_dirs.swap_remove(kept);
        for other in std::mem::replace(&mut launched.own_dirs, vec![kept]) {
            remove_own_dir(&other);
        }
        Ok(launched)
    }

    /// Ends a process no VM started in: its run directory, leaf and own directories go. Answers
    /// whether its end was seen.
    fn end_unused(&self, unit: Launched) -> bool {
        let _ = unit.process.kill();
        let exit = unit.process.exit();
        let ended = exit.wait(self.config.timeouts.kill_exit).is_some();
        let _ = unit.run_dir.remove();
        self.host.retire(unit.leaf, !ended);
        for dir in &unit.own_dirs {
            remove_own_dir(dir);
        }
        // A pooled process whose slot no run took gives it back to the stock as it was.
        if let Some(token) = unit.slot {
            self.host.slot_returned(token);
        }
        ended
    }

    /// The restores whose guest has not answered yet.
    pub fn unanswered_restores(&self) -> u32 {
        self.unanswered.load(Ordering::Relaxed)
    }

    /// The VMMs of restore bursts that still read a page at a time, and when each is told not to.
    pub fn read_advice(&self) -> &NormalAdvice<ApiClient> {
        &self.normal
    }

    /// Keeps the raw bodies of a template catalog's files, so `PUT /cpu-config` sends each
    /// qualified template as the catalog wrote it.
    pub fn keep_template_files(&self, files: &[&[u8]]) -> Result<()> {
        let mut bodies = self.template_bodies.write().map_err(|_| poisoned())?;
        for file in files {
            let mut template = CpuTemplate::parse_helper(file)?;
            template.normalize();
            let body: serde_json::Value = serde_json::from_slice(file)
                .map_err(|error| DriverError::unsupported("a CPU template", error.to_string()))?;
            bodies.insert(template.digest(), body);
        }
        Ok(())
    }

    // ---- shared steps

    fn preflight(&self, start: &StartRequest<'_>) -> Result<()> {
        let description = start.description;
        check_description(description, &self.matrix, &self.proofs())?;
        start.network.check(description)?;
        if description
            .spec()
            .nics
            .iter()
            .any(|nic| nic.queue_pairs != 1)
        {
            return Err(DriverError::unsupported(
                "the VM specification",
                "a Firecracker NIC has exactly one queue pair",
            ));
        }
        let templates = self.templates.read().map_err(|_| poisoned())?;
        templates.check(&description.spec().cpu_template)
    }

    fn drive_options(&self) -> DriveOptions {
        DriveOptions {
            raw_engine: match self.config.features.io_engine {
                agentrun_vmm_ir::IoEngine::Sync => crate::api::model::DriveEngine::Sync,
                agentrun_vmm_ir::IoEngine::Async => crate::api::model::DriveEngine::Async,
            },
            discard: self.config.features.discard,
            opt_io_blocks: self.config.opt_io_blocks(),
            disk_queues: self.config.disk_queues,
        }
    }

    fn tracking(&self, layered: bool) -> bool {
        self.config.track_dirty_pages || layered
    }

    /// Ends a process a start or restore abandons: kill, wait, remove its run directory and
    /// retire its leaf. `not_applied` where all went; `gone` where the directory stays;
    /// `indeterminate` where the process survives.
    fn abandon(
        &self,
        launched: &LaunchedParts,
        operation: &'static str,
        cause: FirecrackerError,
    ) -> DriverError {
        let log = [
            launched.run_dir.vmm_log(),
            launched.run_dir.vmm_dir().join(VMM_LOG_FILE),
        ]
        .into_iter()
        .find(|path| path.exists())
        .unwrap_or_else(|| launched.run_dir.vmm_log());
        warn_tail(
            &launched.backend_id.to_string(),
            "a start the node abandoned",
            &log,
        );
        tracing::warn!(
            backend_id = %launched.backend_id,
            operation,
            cause = ?cause,
            "why the node abandoned the start"
        );
        let _ = launched.process.kill();
        if launched
            .process
            .exit()
            .wait(self.config.timeouts.kill_exit)
            .is_none()
        {
            return backend(operation, Disposition::Indeterminate, cause);
        }
        let removed = launched.run_dir.remove();
        self.host.retire(launched.leaf.clone(), false);
        match removed {
            Ok(()) => backend(operation, Disposition::NotApplied, cause),
            Err(_) => backend(operation, Disposition::Gone, cause),
        }
    }

    /// Claims a launched process for a VM: the leaf's limit, a resizable VM's vCPU cap, the OOM
    /// score, the drive links and the owner manifest, in that order, before the VM is
    /// configured.
    fn claim(
        &self,
        launched: Launched,
        start: &StartRequest<'_>,
        description: VmDescription,
        memory: MemoryState,
        written_pages: Option<WrittenPages>,
        layered: bool,
    ) -> std::result::Result<Arc<VmInner>, Box<(LaunchedParts, FirecrackerError)>> {
        let spec = description.spec();
        let memory_max_bytes = self
            .config
            .overhead
            .memory_max_bytes(spec.size.mem_mib(), spec.size.vcpus());
        let parts = LaunchedParts {
            backend_id: launched.backend_id,
            run_dir: launched.run_dir.clone(),
            leaf: launched.leaf.clone(),
            process: Arc::clone(&launched.process),
        };
        if let Err(error) = self.host.set_memory_max(
            &launched.leaf,
            launched.memory_max.as_ref(),
            memory_max_bytes,
        ) {
            return Err(Box::new((
                parts,
                FirecrackerError::host("write the leaf's memory.max", error),
            )));
        }
        // A resizable VM is built with more vCPUs than its size: its vCPU threads move into the
        // leaf's child when the VM boots or loads, and the child holds them to the size from
        // their first instruction. A VM whose cap is not written does not start.
        if spec.boot.resizable()
            && let Err(error) = self.host.set_vcpu_cap(&launched.leaf, spec.size.vcpus())
        {
            return Err(Box::new((
                parts,
                FirecrackerError::host("write the vCPU cap", error),
            )));
        }
        let priority = Priority::of(spec.priority, spec.size.vcpus());
        if let Some(score) = priority.oom_score_write(launched.oom_score_adj)
            && let Err(error) = launched.process.set_oom_score_adj(score)
        {
            tracing::warn!(backend_id = %launched.backend_id, %error, "the VMM's OOM score was not written");
        }
        for link in plan::links(&description.layout()) {
            let at = launched.run_dir.path().join(&link.name);
            let made = match fs::remove_file(&at) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            }
            .and_then(|()| std::os::unix::fs::symlink(&link.target, &at));
            if let Err(error) = made {
                return Err(Box::new((
                    parts,
                    FirecrackerError::host(format!("link {}", at.display()), error),
                )));
            }
        }
        // Each writable drive's file (a delta writer) is the VMM account's: the VMM opens it to
        // read and write, and the node, as root, still reaches it. The other files of its chain
        // directory (the sealed deltas under the writers) are shared with every VMM's group, to
        // read.
        let mut writers = Vec::new();
        for slot in description
            .layout()
            .drives()
            .iter()
            .filter(|slot| !slot.read_only)
        {
            let file = fs::canonicalize(slot.path.as_path())
                .unwrap_or_else(|_| slot.path.as_path().to_path_buf());
            let regular = fs::metadata(&file).is_ok_and(|meta| meta.is_file());
            if regular && let Err(error) = self.host.give(&file, launched.account.as_ref()) {
                return Err(Box::new((
                    parts,
                    FirecrackerError::host(format!("give {}", file.display()), error),
                )));
            }
            writers.push(file);
        }
        // The writers' chain directory, which is also the VM's delta directory (else the own
        // directory its start kept).
        let chain = chain_dir(&description);
        if let Some(dir) = &chain
            && let Ok(entries) = fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                let sealed =
                    entry.file_type().is_ok_and(|kind| kind.is_file()) && !writers.contains(&path);
                if sealed && let Err(error) = self.host.share(&path) {
                    return Err(Box::new((
                        parts,
                        FirecrackerError::host(format!("share {}", path.display()), error),
                    )));
                }
            }
            // A drive standing on a served device opens it through its alias, made a node of
            // the device in place: owned by user 0 and readable by the VMMs' group, in the chain
            // directory, where the ruleset lets the VMM ask a device's size. The VMM opens no
            // node of `/dev`.
            for alias in served_aliases(dir) {
                if let Err(error) = alias_as_node(&alias, |node| self.host.share(node)) {
                    return Err(Box::new((
                        parts,
                        FirecrackerError::host(
                            format!("give the VMM a node of {}", alias.display()),
                            error,
                        ),
                    )));
                }
            }
        }
        let manifest = OwnerManifest {
            version: OWNER_MANIFEST_VERSION,
            backend_id: launched.backend_id,
            pid: launched.process.pid(),
            process_start_ticks: launched.process.start_ticks(),
            owner_lease: start.owner.clone(),
            template: start.template.to_string(),
            network_adapter_profile_version: start.network_adapter_profile_version,
            io_engine: Some(self.config.features.io_engine),
            track_dirty_pages: Some(self.tracking(layered)),
            written_pages,
            spec: description,
            netns_path: self.config.netns_path.clone(),
            tap_queue_fds: (0..start.network.queue_count()).map(plan::tap_fd).collect(),
            memory,
            attached_fs: Vec::new(),
        };
        if let Err(error) = write_owner_manifest(launched.run_dir.path(), &manifest) {
            return Err(Box::new((
                parts,
                FirecrackerError::refused(error.to_string()),
            )));
        }
        // Only now: a taken process has one of the two files at each moment, so a start after a
        // crash finds it. Where both stand, the manifest is the one that counts.
        let _ = std::fs::remove_file(launched.run_dir.pool_marker());
        self.host.leaves().owe_share(
            launched.leaf.clone(),
            owed_share(
                manifest.spec.spec().priority,
                manifest.spec.spec().size.vcpus(),
            ),
        );
        let api = ApiClient::new(launched.run_dir.vmm_dir().join(API_SOCKET));
        let delta_dir = chain.or_else(|| launched.own_dirs.first().cloned());
        Ok(Arc::new(VmInner {
            backend_id: launched.backend_id,
            run_dir: launched.run_dir,
            leaf: launched.leaf,
            process: launched.process,
            memory_max: launched.memory_max,
            account: launched.account,
            delta_dir,
            api: Mutex::new(api),
            state: Mutex::new(VmState {
                manifest,
                phase: Phase::Restored,
                memory_max_bytes,
                raised_for: None,
                rounds: Rounds::default(),
                held: None,
                captured: false,
                saved_limits: None,
                unanswered: false,
                advised_random: false,
                devices: Vec::new(),
                mapped_layers: Some(Vec::new()),
                loaded: None,
            }),
            released: std::sync::atomic::AtomicBool::new(false),
            signalled: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    /// Moves the files the VMM made in `vmm/` into the run directory and points the client at
    /// the moved socket.
    fn take_vmm_files(&self, inner: &VmInner) -> std::result::Result<(), FirecrackerError> {
        inner
            .run_dir
            .take_vmm_files(&MOVED_SOCKETS, &[VMM_LOG_FILE])
            .map_err(|error| {
                FirecrackerError::host("move the VMM's files into its run directory", error)
            })?;
        let mut api = inner.api.lock();
        *api = api.moved_to(inner.run_dir.api_socket());
        Ok(())
    }

    fn parts(inner: &VmInner) -> LaunchedParts {
        LaunchedParts {
            backend_id: inner.backend_id,
            run_dir: inner.run_dir.clone(),
            leaf: inner.leaf.clone(),
            process: Arc::clone(&inner.process),
        }
    }

    /// Releases an exited VM once: its run directory goes and its leaf is retired.
    pub(crate) fn release(&self, inner: &VmInner) {
        if !inner.release_once() {
            return;
        }
        self.release_counters(inner);
        if let Err(error) = inner.run_dir.remove() {
            tracing::warn!(backend_id = %inner.backend_id, %error, "a run directory was not removed");
        }
        self.host.retire(inner.leaf.clone(), false);
    }

    /// Forgets an ending VM in the driver's counts: its owed share, its read advice and its
    /// unanswered restore.
    pub(crate) fn release_counters(&self, inner: &VmInner) {
        self.host.leaves().forget_share(&inner.leaf);
        self.normal.forget(inner.backend_id);
        let mut state = inner.state.lock();
        if std::mem::take(&mut state.unanswered) {
            self.unanswered.fetch_sub(1, Ordering::Relaxed);
            self.bursts.end(&std::mem::take(&mut state.devices));
        }
    }

    /// Reads the VM's state with `GET /`.
    pub(crate) fn instance_state(&self, inner: &VmInner) -> Option<String> {
        inner
            .api()
            .get::<InstanceInfo>(&ApiCall::GetInstanceInfo, self.config.timeouts.control)
            .ok()
            .map(|info| info.state)
    }

    /// Pauses the vCPUs. A failed request is settled by the state `GET /` reads: paused is done,
    /// running is `still_running`, anything else `indeterminate`.
    pub(crate) fn pause(&self, inner: &VmInner, operation: &'static str) -> Result<()> {
        let paused = inner.api().call(
            &ApiCall::PatchVm(VmRunState::Paused),
            &[],
            self.config.timeouts.pause_resume,
        );
        let Err(error) = paused else {
            return Ok(());
        };
        match self.instance_state(inner).as_deref() {
            Some(InstanceInfo::PAUSED) => Ok(()),
            Some(InstanceInfo::RUNNING) => {
                Err(backend(operation, Disposition::StillRunning, error))
            }
            _ => Err(backend(operation, Disposition::Indeterminate, error)),
        }
    }

    /// Runs the vCPUs. A failed request is settled by the state `GET /` reads: running is done,
    /// paused is `not_applied`, anything else `indeterminate`.
    pub(crate) fn resume(&self, inner: &VmInner, operation: &'static str) -> Result<()> {
        self.resume_over(inner, None, operation)
    }

    /// [`Self::resume`] over `connection` where one is kept, else over a connection of its own.
    pub(crate) fn resume_over(
        &self,
        inner: &VmInner,
        connection: Option<&ApiConnection>,
        operation: &'static str,
    ) -> Result<()> {
        let call = ApiCall::PatchVm(VmRunState::Resumed);
        let bound = self.config.timeouts.pause_resume;
        let resumed = match connection {
            Some(connection) => connection.call(&call, &[], bound),
            None => inner.api().call(&call, &[], bound),
        };
        let Err(error) = resumed else {
            return Ok(());
        };
        match self.instance_state(inner).as_deref() {
            Some(InstanceInfo::RUNNING) => Ok(()),
            Some(InstanceInfo::PAUSED) => Err(backend(operation, Disposition::NotApplied, error)),
            _ => Err(backend(operation, Disposition::Indeterminate, error)),
        }
    }

    /// Rewrites the owner manifest after `change`.
    pub(crate) fn update_manifest(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        change: impl FnOnce(&mut OwnerManifest),
    ) -> Result<()> {
        let mut manifest = state.manifest.clone();
        change(&mut manifest);
        write_owner_manifest(inner.run_dir.path(), &manifest)?;
        state.manifest = manifest;
        Ok(())
    }

    /// Settles a harvest whose answer never came: a request the VMM answers at once proves the
    /// harvest ended; a set that decodes whole joins the journal, anything else means the VMM took
    /// nothing. A settle with no answer refuses the exchange as `indeterminate`.
    pub(crate) fn settle_rounds(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        operation: &'static str,
    ) -> Result<()> {
        let Some(lent) = LentSet::left_in(inner.run_dir.path()) else {
            state.rounds.unsettled = false;
            return Ok(());
        };
        let bound = self
            .config
            .timeouts
            .snapshot(state.manifest.spec.memory_bytes());
        if let Err(error) = inner.api().call(&ApiCall::GetInstanceInfo, &[], bound) {
            state.rounds.unsettled = true;
            return Err(backend(operation, Disposition::Indeterminate, error));
        }
        if lent.read().is_ok() {
            let number = crate::rounds::next_number(&state.rounds);
            if let Ok(path) = lent.journal(inner.run_dir.path(), number) {
                state.rounds.journal.push(path);
            }
        }
        let _ = lent.remove();
        state.rounds.unsettled = false;
        Ok(())
    }

    /// Gives back every set of the journal, oldest first; a set the node cannot read counts as
    /// one it cannot give back.
    pub(crate) fn give_back_journal(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        operation: &'static str,
    ) -> Result<()> {
        self.settle_rounds(inner, state, operation)?;
        let bound = self
            .config
            .timeouts
            .snapshot(state.manifest.spec.memory_bytes());
        while let Some(set) = state.rounds.journal.first().cloned() {
            let bytes = fs::read(&set).map_err(|error| {
                host_error(
                    operation,
                    Disposition::NotApplied,
                    "read a set of the journal",
                    error,
                )
            })?;
            self.give_back_set(inner, &bytes, bound, operation)?;
            let _ = fs::remove_file(&set);
            state.rounds.journal.remove(0);
        }
        state.rounds.taken = 0;
        Ok(())
    }

    /// Gives one set's bytes back to the VMM's record.
    pub(crate) fn give_back_set(
        &self,
        inner: &VmInner,
        bytes: &[u8],
        bound: Duration,
        operation: &'static str,
    ) -> Result<()> {
        let owner = inner.account.map(|account| (account.uid, account.gid));
        let lent = LentSet::prepare(inner.run_dir.path(), owner, bytes).map_err(|error| {
            host_error(
                operation,
                Disposition::NotApplied,
                "lend a set to give back",
                error,
            )
        })?;
        let call = ApiCall::DirtyPagesRestore(crate::api::model::DirtyBitmap {
            bitmap_path: crate::rounds::bitmap_path(),
        });
        let answered = inner.api().call(&call, &[], bound);
        let _ = lent.remove();
        answered.map(drop).map_err(|error| {
            let disposition = if error.answered() {
                Disposition::NotApplied
            } else {
                Disposition::Indeterminate
            };
            backend(operation, disposition, error)
        })
    }

    fn boot(&self, op: OperationId, request: &CreateRequest<'_>) -> Result<FirecrackerVm> {
        let start = &request.start;
        let mut laps = StepLaps::start(start.steps);
        self.preflight(start)?;
        let Some(kernel) = request.kernel else {
            return Err(DriverError::unsupported(
                "create",
                "a Firecracker guest boots a kernel",
            ));
        };
        let description = start.description.clone();
        // The line is bounded before the VM takes a process.
        plan::kernel_command_line(&description, request.boot_args, &request.boot_line)
            .map_err(|error| DriverError::unsupported("create", error.to_string()))?;
        let template = {
            let templates = self.templates.read().map_err(|_| poisoned())?;
            if templates.derived {
                None
            } else {
                let bodies = self.template_bodies.read().map_err(|_| poisoned())?;
                Some(
                    bodies
                        .get(&description.spec().cpu_template)
                        .cloned()
                        .ok_or_else(|| {
                            DriverError::unsupported(
                                "create",
                                "the pinned CPU template's body is not kept",
                            )
                        })?,
                )
            }
        };
        laps.lap(StartStep::Prepare);
        let launched = self.start_process(start, &description)?;
        let inner = self
            .claim(
                launched,
                start,
                description.clone(),
                MemoryState::BOOTED,
                None,
                false,
            )
            .map_err(|failed| self.abandon(&failed.0, "create", failed.1))?;
        laps.lap(StartStep::Claim);
        let calls = plan::boot_calls(
            BootInputs {
                description: &description,
                kernel: kernel.as_str(),
                boot_args: request.boot_args,
                boot_line: request.boot_line,
                cpu_template: template.as_ref(),
                track_dirty_pages: self.tracking(false),
                drives: self.drive_options(),
            },
            &crate::capture::is_delta,
        )
        .map_err(|error| self.abandon(&Self::parts(&inner), "create", error))?;
        for call in &calls {
            if *call == ApiCall::InstanceStart {
                self.take_vmm_files(&inner)
                    .map_err(|error| self.abandon(&Self::parts(&inner), "create", error))?;
            }
            inner
                .api()
                .call(call, &[], self.boot_bound(call))
                .map_err(|error| self.abandon(&Self::parts(&inner), "create", error))?;
        }
        inner.state.lock().phase = Phase::Running;
        laps.lap(StartStep::Configure);
        tracing::debug!(backend_id = %inner.backend_id, %op, "booted");
        Ok(FirecrackerVm { inner })
    }

    /// The bound of one of a boot's requests: the last of them reads the guest's kernel.
    pub(crate) fn boot_bound(&self, call: &ApiCall) -> Duration {
        match call {
            ApiCall::InstanceStart => self.config.timeouts.boot,
            _ => self.config.timeouts.control,
        }
    }

    fn load(&self, op: OperationId, request: &RestoreRequest<'_>) -> Result<FirecrackerVm> {
        let start = &request.start;
        let mut laps = StepLaps::start(start.steps);
        self.preflight(start)?;
        check_restore(&request.memory, request.mode, &self.matrix, &self.proofs())?;
        let saved = CheckpointManifest::read(request.checkpoint)
            .map_err(|error| DriverError::unsupported("restore", error.to_string()))?
            .ok_or_else(|| {
                DriverError::unsupported(
                    "restore",
                    format!(
                        "{} holds no Firecracker checkpoint",
                        request.checkpoint.display()
                    ),
                )
            })?;
        if !self.format_key.reads(&saved.format_key) {
            return Err(DriverError::unsupported(
                "restore",
                "this node does not read the checkpoint's restore format",
            ));
        }
        if let MemorySource::LocalImage { path, .. } | MemorySource::Layers { base: path, .. } =
            &request.memory
            && crate::manifest::maps_own_diff(&saved, request.checkpoint, path)
        {
            return Err(DriverError::unsupported(
                "restore",
                "the checkpoint's memory is a diff: it is never mapped as an image or a base",
            ));
        }
        let saved_description = saved
            .description()
            .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
        let asked = start.description.spec();
        let had = saved_description.spec();
        if had.runtime != asked.runtime || had.boot != asked.boot {
            return Err(DriverError::unsupported(
                "restore",
                "the checkpoint's runtime or boot shape is not the VM's",
            ));
        }
        if had.cpu_template != asked.cpu_template {
            return Err(DriverError::unsupported(
                "restore",
                "the checkpoint's CPU template is not the VM's",
            ));
        }
        let description = start
            .description
            .with_size(had.size)
            .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
        // A guest the memory device serves is layered over it, as one over a base file.
        let layered = matches!(
            request.memory,
            MemorySource::Layers { .. } | MemorySource::Device { .. } | MemorySource::Pager { .. }
        );
        let pager = match &request.memory {
            MemorySource::Pager { pager, .. } => Some(*pager),
            _ => None,
        };
        let (memory_state, load_path, runs_of, lent) = match &request.memory {
            MemorySource::LocalImage { path, .. } => (
                MemoryState::Booted {
                    base: HostPath::from_path(path).ok(),
                    top: None,
                },
                LoadPath::Link(path.to_path_buf()),
                Some(path.to_path_buf()),
                None,
            ),
            MemorySource::Layers { base, layers, runs } => {
                let lent = match (layers.is_empty(), runs) {
                    (true, _) => None,
                    (false, Some(runs)) => {
                        // A device's node states no length; its run table is checked by its pages.
                        let size = fs::metadata(base)
                            .ok()
                            .filter(|meta| {
                                !std::os::unix::fs::FileTypeExt::is_block_device(&meta.file_type())
                            })
                            .map(|m| m.len());
                        Some(MemoryLayer::open(runs, layers, size).map_err(|error| {
                            DriverError::unsupported("restore", error.to_string())
                        })?)
                    }
                    (false, None) => {
                        return Err(DriverError::unsupported(
                            "restore",
                            "memory layers lent without their run table",
                        ));
                    }
                };
                let base_path = HostPath::from_path(base)
                    .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
                let devices = if is_block_device(base) {
                    vec![base_path.clone()]
                } else {
                    Vec::new()
                };
                (
                    MemoryState::Layered {
                        base: base_path,
                        top: layers.first().and_then(|p| HostPath::from_path(p).ok()),
                        devices,
                    },
                    LoadPath::Absolute(base.to_path_buf()),
                    Some(base.to_path_buf()),
                    lent,
                )
            }
            MemorySource::Device { device } => {
                let path = device.path().ok_or_else(|| {
                    DriverError::unsupported("restore", "the memory device names no node")
                })?;
                let node = HostPath::from_path(path)
                    .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
                (
                    MemoryState::Layered {
                        base: node.clone(),
                        top: None,
                        devices: vec![node],
                    },
                    LoadPath::Absolute(path.to_path_buf()),
                    None,
                    None,
                )
            }
            MemorySource::Pager { base, .. } => (
                MemoryState::Layered {
                    base: HostPath::from_path(base)
                        .map_err(|error| DriverError::unsupported("restore", error.to_string()))?,
                    top: None,
                    devices: Vec::new(),
                },
                LoadPath::Pager,
                None,
                None,
            ),
        };
        // Pagemap takes a VM's written pages only where it loads with tracking on. A page that a
        // pager installed looks there as one that the guest wrote.
        let pagemap = self.config.features.pagemap && self.tracking(layered) && pager.is_none();
        let written = Some(if pagemap {
            WrittenPages::Pagemap
        } else {
            WrittenPages::DirtyLog
        });
        let runs = runs_of
            .as_deref()
            .and_then(|path| self.data_runs.runs(path))
            .map(|runs| runs.as_ref().clone());
        // Counted among the unanswered from its start, itself included, before its advice is
        // decided; by every block device its memory maps, by number.
        let mapped: Vec<&Path> = match &request.memory {
            MemorySource::Layers { base, layers, .. } => std::iter::once(*base)
                .chain(layers.iter().map(PathBuf::as_path))
                .collect(),
            MemorySource::Device { device } => device.path().into_iter().collect(),
            MemorySource::LocalImage { .. } | MemorySource::Pager { .. } => Vec::new(),
        };
        let counted = crate::burst::Counted::begin(&self.unanswered);
        let slot = self
            .bursts
            .begin(&agentrun_vmm_driver::device_burst::device_numbers(mapped));
        let advice = (self.config.features.read_advice
            && self.config.burst_restores_at > 0
            && counted.restores() >= self.config.burst_restores_at
            && slot.crowded())
        .then_some(ReadAdvice::Random);
        laps.lap(StartStep::Prepare);
        let launched = self.start_process(start, &description)?;
        let inner = self
            .claim(
                launched,
                start,
                description.clone(),
                memory_state,
                written,
                layered,
            )
            .map_err(|failed| self.abandon(&failed.0, "restore", failed.1))?;
        laps.lap(StartStep::Claim);
        let parts = Self::parts(&inner);
        let fail = |error: FirecrackerError| self.abandon(&parts, "restore", error);
        // The checkpoint's files are linked into the VM's delta directory, which the restore
        // laid out in the checkpoint's shard: no link crosses filesystems, as one into the run
        // directory, on the system directory's, would where the two are apart.
        let Some(delta_dir) = inner.delta_dir.clone() else {
            return Err(fail(FirecrackerError::refused(
                "the VM has no delta directory to link its checkpoint's files into",
            )));
        };
        let state_link = delta_dir.join(RESTORE_STATE);
        let memory_link = delta_dir.join(RESTORE_MEMORY);
        let pager_link = inner.run_dir.path().join(RESTORE_PAGER);
        let unlink = || {
            let _ = fs::remove_file(&state_link);
            let _ = fs::remove_file(&memory_link);
            if pager.is_some() {
                let _ = fs::remove_file(&pager_link);
            }
        };
        let paged = |what: &str, error: agentrun_error::BoxError| {
            FirecrackerError::refused(format!("{what}: {error}"))
        };
        let linked = (|| {
            link_into(&request.checkpoint.join(&saved.state_path), &state_link)?;
            self.host
                .share(&state_link)
                .map_err(|error| FirecrackerError::host("share the restore's state", error))?;
            match &load_path {
                LoadPath::Link(path) => {
                    link_into(path, &memory_link)?;
                    self.host.share(&memory_link).map_err(|error| {
                        FirecrackerError::host("share the restore's memory", error)
                    })?;
                }
                // A base the VMM maps where it lies: the run's link of a file, which the VMMs'
                // group reads; a device's node is the device's own.
                LoadPath::Absolute(path) if !is_block_device(path) => {
                    self.host.share(path).map_err(|error| {
                        FirecrackerError::host("share the restore's memory base", error)
                    })?;
                }
                // A memory device is opened through a node of it in the run directory, owned by
                // user 0 and readable by the VMMs' group: the VMM's account opens no node of
                // `/dev`.
                LoadPath::Absolute(path) => {
                    let node = inner.run_dir.path().join(RESTORE_MEMORY_DEVICE);
                    make_device_node(path, &node).map_err(|error| {
                        FirecrackerError::host("make the memory device's node", error)
                    })?;
                    self.host.share(&node).map_err(|error| {
                        FirecrackerError::host("share the memory device's node", error)
                    })?;
                    fs::set_permissions(&node, std::os::unix::fs::PermissionsExt::from_mode(0o440))
                        .map_err(|error| {
                            FirecrackerError::host("share the memory device's node", error)
                        })?;
                }
                // The pager binds its socket for this process alone, once it is told of it.
                LoadPath::Pager => {
                    if let Some(pager) = pager {
                        let vmm = PagedVmm {
                            pid: inner.process.pid(),
                            start_ticks: inner.process.start_ticks(),
                            uid: (inner.account.as_ref())
                                .map_or_else(|| rustix::process::geteuid().as_raw(), |a| a.uid),
                        };
                        let socket = (pager.arrive(vmm, start.deadline))
                            .map_err(|error| paged("the pager listens for no VMM", error))?;
                        fs::hard_link(&socket, &pager_link).map_err(|error| {
                            FirecrackerError::host("link the pager's socket", error)
                        })?;
                    }
                }
            }
            Ok::<_, FirecrackerError>(())
        })();
        if let Err(error) = linked {
            unlink();
            return Err(fail(error));
        }
        let memory = match &load_path {
            LoadPath::Link(_) => LoadMemory::File {
                path: memory_link.to_string_lossy().into_owned(),
                runs,
            },
            LoadPath::Absolute(path) if is_block_device(path) => LoadMemory::File {
                path: RESTORE_MEMORY_DEVICE.to_string(),
                runs: None,
            },
            LoadPath::Absolute(path) => LoadMemory::File {
                path: path.to_string_lossy().into_owned(),
                runs,
            },
            LoadPath::Pager => LoadMemory::Uffd {
                path: RESTORE_PAGER.to_string(),
            },
        };
        let pagemap_fd: Option<OwnedFd> = if pagemap {
            match crate::written::open_pagemap(inner.process.pid()) {
                Ok(fd) => Some(fd),
                Err(error) => {
                    unlink();
                    return Err(fail(FirecrackerError::host(
                        "open the VMM's pagemap",
                        error,
                    )));
                }
            }
        } else {
            None
        };
        // What the VMM maps from each lent layer, read before it is lent; a layer that cannot
        // be read leaves them unknown.
        inner.state.lock().mapped_layers = match &lent {
            Some(lent) => lent.sources().ok(),
            None => Some(Vec::new()),
        };
        let calls = plan::restore_calls(&RestoreInputs {
            description: &description,
            pagemap,
            layers: lent.as_ref().map(MemoryLayer::count),
            advice,
            state: state_link.to_string_lossy().into_owned(),
            memory,
            track_dirty_pages: self.tracking(layered),
        });
        let load_bound = self.config.timeouts.snapshot(description.memory_bytes());
        laps.lap(StartStep::Stage);
        // The calls before the guest runs share one connection, kept for the limiters and the
        // resume.
        let connection = Arc::new(inner.api().connection());
        let mut result = Ok(());
        for call in &calls {
            let (fds, bound): (Vec<BorrowedFd<'_>>, Duration) = match call {
                ApiCall::WrittenPages(_) => (
                    pagemap_fd.iter().map(std::os::fd::AsFd::as_fd).collect(),
                    self.config.timeouts.control,
                ),
                ApiCall::MemoryLayers(_) => (
                    lent.as_ref().map(MemoryLayer::fds).unwrap_or_default(),
                    self.config.timeouts.control,
                ),
                ApiCall::SnapshotLoad(_) => (Vec::new(), load_bound),
                _ => (Vec::new(), self.config.timeouts.control),
            };
            let subject = || StepSubject {
                backend_id: inner.backend_id.to_string(),
                pid: inner.process.pid(),
                leaf: inner.leaf.path().to_path_buf(),
                log: inner.run_dir.vmm_dir().join(VMM_LOG_FILE),
            };
            let _watch = match call {
                ApiCall::MemoryLayers(_) => Some(self.slow.watch(Step::MemoryLayers, subject())),
                ApiCall::SnapshotLoad(_) => Some(self.slow.watch(Step::SnapshotLoad, subject())),
                _ => None,
            };
            if let Err(error) = connection.call(call, &fds, bound) {
                result = Err(error);
                break;
            }
        }
        // The load itself may have touched pages that the pager answered: it served before, or the
        // load would not have ended. Its receipt says so, and no vCPU runs without it.
        if let (Ok(()), Some(pager)) = (&result, pager) {
            result = (pager.armed(start.deadline))
                .map_err(|error| paged("the pager serves no fault of the guest", error));
        }
        laps.lap(StartStep::Load);
        unlink();
        drop(lent);
        drop(pagemap_fd);
        if let Err(error) = result {
            return Err(fail(error));
        }
        if let Err(error) = self.take_vmm_files(&inner) {
            return Err(fail(error));
        }
        {
            let mut state = inner.state.lock();
            state.saved_limits = Some(had.limits);
            state.loaded = Some(connection);
            state.unanswered = true;
            state.advised_random = advice.is_some();
            state.devices = slot.keep();
        }
        counted.keep();
        crate::burst::METRICS.restore_read(advice.is_some());
        laps.lap(StartStep::Settle);
        tracing::debug!(backend_id = %inner.backend_id, %op, "restored");
        Ok(FirecrackerVm { inner })
    }

    fn template_from_host(&self) -> Result<CpuTemplate> {
        let Some(helper) = &self.config.template_helper else {
            return Err(DriverError::CpuTemplate {
                reason: "a catalog is configured and the node names no CPU template helper".into(),
                location: snafu::location!(),
            });
        };
        let out = self
            .config
            .system_dir
            .join(format!("cpu-template-dump.{}.json", std::process::id()));
        let ran = std::process::Command::new(helper)
            .args(["template", "dump", "--output"])
            .arg(&out)
            .env_clear()
            .output();
        let refuse = |reason: String| DriverError::CpuTemplate {
            reason,
            location: snafu::location!(),
        };
        let output =
            ran.map_err(|error| refuse(format!("the CPU template helper does not run: {error}")))?;
        if !output.status.success() {
            return Err(refuse(format!(
                "the CPU template helper failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let bytes = fs::read(&out)
            .map_err(|error| refuse(format!("the host's template cannot be read: {error}")));
        let _ = fs::remove_file(&out);
        let mut template = CpuTemplate::parse_helper(&bytes?)?;
        template.normalize();
        Ok(template)
    }
}

/// The parts of a launched process an abandoned start ends.
#[derive(Debug)]
pub(crate) struct LaunchedParts {
    backend_id: agentrun_identity::BackendId,
    run_dir: agentrun_vmm_driver::jail::run_dir::RunDir,
    leaf: agentrun_vmm_driver::jail::cgroup::CgroupLeaf,
    process: Arc<dyn VmmProcess>,
}

enum LoadPath {
    /// A file the restore hard-links into the VM's delta directory.
    Link(PathBuf),
    /// A file the VMM opens where it is.
    Absolute(PathBuf),
    /// The pager's socket.
    Pager,
}

/// Makes `node` a block device node of the device `device` names (the same device number),
/// owned by the caller and readable by no one else until it is shared.
pub fn make_device_node(device: &Path, node: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let number = fs::metadata(device)?.rdev();
    match fs::remove_file(node) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    mknod_block(node, number)
}

#[cfg(target_os = "linux")]
fn mknod_block(node: &Path, number: u64) -> io::Result<()> {
    rustix::fs::mknodat(
        rustix::fs::CWD,
        node,
        rustix::fs::FileType::BlockDevice,
        rustix::fs::Mode::from_raw_mode(0o400),
        number,
    )
    .map_err(io::Error::from)
}

#[cfg(not(target_os = "linux"))]
fn mknod_block(_node: &Path, _number: u64) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a block device node is made on Linux only",
    ))
}

fn is_block_device(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    fs::metadata(path).is_ok_and(|m| m.file_type().is_block_device())
}

/// Hard-links `from` as `to`, an existing name removed first; a link across filesystems is
/// refused with its cause.
fn link_into(from: &Path, to: &Path) -> std::result::Result<(), FirecrackerError> {
    match fs::remove_file(to) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(FirecrackerError::host(
                format!("remove {}", to.display()),
                error,
            ));
        }
    }
    fs::hard_link(from, to).map_err(|error| {
        if error.raw_os_error() == Some(18) {
            FirecrackerError::refused(format!(
                "{} is not on the filesystem of the VM's delta directory: the VM is not laid out in its checkpoint's shard",
                from.display()
            ))
        } else {
            FirecrackerError::host(format!("link {} as {}", from.display(), to.display()), error)
        }
    })
}

fn network_fds<'a>(start: &StartRequest<'a>) -> Vec<BorrowedFd<'a>> {
    match &start.network {
        agentrun_vmm_driver::NetworkAttachment::None => Vec::new(),
        agentrun_vmm_driver::NetworkAttachment::JailTaps { queues, .. } => {
            queues.iter().filter_map(|queue| queue.fd()).collect()
        }
    }
}

fn poisoned() -> DriverError {
    DriverError::failed(
        "the Firecracker driver",
        Disposition::NotApplied,
        "a lock was poisoned",
    )
}

/// The helper format of a template: what `PUT /cpu-config` takes.
pub fn helper_body(template: &CpuTemplate) -> serde_json::Value {
    let mut leaves: std::collections::BTreeMap<(u32, u32), Vec<serde_json::Value>> =
        std::collections::BTreeMap::new();
    for (key, bits) in template.cpuid() {
        leaves
            .entry((key.leaf, key.subleaf))
            .or_default()
            .push(serde_json::json!({
                "register": key.register.as_str(),
                "bitmap": format!("0b{}", bits.text()),
            }));
    }
    let cpuid: Vec<serde_json::Value> = leaves
        .into_iter()
        .map(|((leaf, subleaf), modifiers)| {
            serde_json::json!({
                "leaf": format!("{leaf:#x}"),
                "subleaf": format!("{subleaf:#x}"),
                "flags": 0,
                "modifiers": modifiers,
            })
        })
        .collect();
    let msrs: Vec<serde_json::Value> = template
        .msrs()
        .iter()
        .map(|(address, bits)| serde_json::json!({ "addr": format!("{address:#x}"), "bitmap": format!("0b{}", bits.text()) }))
        .collect();
    serde_json::json!({
        "cpuid_modifiers": cpuid,
        "msr_modifiers": msrs,
    })
}

impl Driver for FirecrackerDriver {
    type Vm = FirecrackerVm;

    fn capabilities(&self) -> &CapabilityMatrix {
        &self.matrix
    }

    fn restore_format_key(&self) -> RestoreFormatKey {
        self.format_key.clone()
    }

    fn cpu_templates(&self, catalog: Option<&CpuTemplateCatalog>) -> Result<CpuTemplateSet> {
        let set = match catalog {
            None => derived_set(&self.config.host_cpu_identity),
            Some(catalog) => {
                let host = self.template_from_host()?;
                let set = qualify(catalog, Some(&host))?;
                let mut bodies = self.template_bodies.write().map_err(|_| poisoned())?;
                bodies.retain(|digest, _| set.qualifies(digest));
                for entry in catalog.entries() {
                    let digest = entry.digest();
                    if !set.qualifies(&digest) {
                        continue;
                    }
                    // The catalog file's own body, as the operator wrote it.
                    if let Some(body) = catalog.body(&digest) {
                        bodies.insert(digest, body.clone());
                        continue;
                    }
                    if bodies.contains_key(&digest) {
                        continue;
                    }
                    // A body rebuilt from the parsed template is kept only where it names the
                    // same template: KVM capabilities are kept only from the catalog's files.
                    let body = helper_body(entry);
                    let same = serde_json::to_vec(&body)
                        .ok()
                        .and_then(|bytes| CpuTemplate::parse_helper(&bytes).ok())
                        .map(|mut rebuilt| {
                            rebuilt.normalize();
                            rebuilt.digest() == digest
                        })
                        .unwrap_or(false);
                    if same {
                        bodies.insert(digest, body);
                    }
                }
                set
            }
        };
        *self.templates.write().map_err(|_| poisoned())? = set.clone();
        Ok(set)
    }

    fn probe(&self) -> ProbeReport {
        let facts = &self.config.facts;
        let mut lines = vec![
            ProbeLine {
                feature: "firecracker",
                available: true,
                detail: format!(
                    "version {}, state format {}.{}",
                    facts.version, facts.state_format.0, facts.state_format.1
                ),
            },
            ProbeLine {
                feature: "firecracker_vm_ahead",
                available: facts.names("--create-vm-ahead"),
                detail: "--create-vm-ahead".into(),
            },
            ProbeLine {
                feature: "firecracker_threads_ahead",
                available: facts.names("--threads-ahead"),
                detail: "--threads-ahead".into(),
            },
        ];
        let features = &self.config.features;
        for (feature, available) in [
            (
                "firecracker_io_uring",
                features.io_engine == agentrun_vmm_ir::IoEngine::Async,
            ),
            ("firecracker_direct_io", features.direct_io_block_devices),
            ("firecracker_discard", features.discard),
            ("firecracker_rounds", features.rounds),
            ("firecracker_pagemap", features.pagemap),
            ("firecracker_read_advice", features.read_advice),
        ] {
            lines.push(ProbeLine {
                feature,
                available,
                detail: if available { "on".into() } else { "off".into() },
            });
        }
        ProbeReport { lines }
    }

    fn vm_description(&self, vm: &FirecrackerVm) -> Option<VmDescription> {
        Some(vm.inner.description())
    }

    fn vm_shape(&self, vm: &FirecrackerVm) -> VmShape {
        let description = vm.inner.description();
        VmShape {
            boot: description.spec().boot,
            size: description.spec().size,
        }
    }

    fn exit_fd<'a>(&self, vm: &'a FirecrackerVm) -> Option<BorrowedFd<'a>> {
        vm.inner.process.exit_fd()
    }

    fn vm_usage(&self, vm: &FirecrackerVm) -> Option<UsageRead> {
        let (host, leaf) = (Arc::clone(&self.host), vm.inner.leaf.clone());
        Some(UsageRead::new(move || host.usage(&leaf)))
    }

    fn usage_of_all(&self) -> Option<UsageRead> {
        let host = Arc::clone(&self.host);
        Some(UsageRead::new(move || host.usage_of_all()))
    }

    fn process_stock(&self) -> Option<StockDepth> {
        self.host.stock_depth()
    }

    fn vm_oom_kills(&self, vm: &FirecrackerVm) -> Option<u64> {
        self.host.oom_kills(&vm.inner.leaf)
    }

    fn create(&self, op: OperationId, request: CreateRequest<'_>) -> Result<FirecrackerVm> {
        self.boot(op, &request)
    }

    fn restore(&self, op: OperationId, request: RestoreRequest<'_>) -> Result<FirecrackerVm> {
        self.load(op, &request)
    }

    fn read_ahead(&self, image: &Path, runs: &[agentrun_vmm_driver::ByteRun]) {
        self.read_ahead
            .start(image, runs, self.unanswered.load(Ordering::Relaxed));
    }

    fn reconnect_io(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let inner = &vm.inner;
        let (description, saved, loaded) = {
            let state = inner.state.lock();
            if state.phase != Phase::Restored {
                return Err(DriverError::failed(
                    "reconnect_io",
                    Disposition::NotApplied,
                    format!("the VM is {:?}", state.phase),
                ));
            }
            (
                state.manifest.spec.clone(),
                state
                    .saved_limits
                    .unwrap_or(description_limits(&state.manifest)),
                state.loaded.clone(),
            )
        };
        let connection = loaded.unwrap_or_else(|| Arc::new(inner.api().connection()));
        for call in plan::reconnect_calls(&description, &saved) {
            connection
                .call(&call, &[], self.config.timeouts.control)
                .map_err(|error| backend("reconnect_io", Disposition::NotApplied, error))?;
        }
        let _ = op;
        Ok(())
    }

    fn resume_restored(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let inner = &vm.inner;
        let mut state = inner.state.lock();
        if state.phase != Phase::Restored {
            return Err(DriverError::failed(
                "resume_restored",
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        let loaded = state.loaded.take();
        self.resume_over(inner, loaded.as_deref(), "resume_restored")?;
        state.phase = Phase::Running;
        let _ = op;
        Ok(())
    }

    fn guest_answered(&self, vm: &FirecrackerVm) {
        let inner = &vm.inner;
        self.host.leaves().guest_answered(&inner.leaf);
        let advised = {
            let mut state = inner.state.lock();
            if std::mem::take(&mut state.unanswered) {
                self.unanswered.fetch_sub(1, Ordering::Relaxed);
                self.bursts.end(&std::mem::take(&mut state.devices));
            }
            std::mem::take(&mut state.advised_random)
        };
        if advised {
            let exit = inner.process.exit();
            self.normal
                .answered(inner.backend_id, inner.api(), exit, Instant::now());
        }
    }

    fn suspend(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let inner = &vm.inner;
        let mut state = inner.state.lock();
        if state.phase != Phase::Running {
            return Err(DriverError::failed(
                "suspend",
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        self.pause(inner, "suspend")?;
        state.phase = Phase::Suspended;
        let _ = op;
        Ok(())
    }

    fn unsuspend(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let inner = &vm.inner;
        let mut state = inner.state.lock();
        if state.phase == Phase::Running {
            // It runs already: a control process that died after the resume asks again, and
            // what follows the resume (a thaw of the guest) is still owed.
            return Ok(());
        }
        if state.phase != Phase::Suspended {
            return Err(DriverError::failed(
                "unsuspend",
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        self.resume(inner, "unsuspend")?;
        state.phase = Phase::Running;
        let _ = op;
        Ok(())
    }

    fn end(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let _ = op;
        if vm.inner.process.exit().status().is_some() {
            return Ok(());
        }
        vm.inner
            .signal()
            .map_err(|error| host_error("end", Disposition::Indeterminate, "send SIGKILL", error))
    }

    fn wait_ended(&self, vm: &FirecrackerVm, timeout: Duration) -> Option<ExitStatus> {
        vm.inner.process.exit().wait(timeout)
    }

    fn when_ended(&self, vm: &FirecrackerVm) -> ExitWatch {
        vm.inner.process.exit()
    }

    fn kill(
        &self,
        op: OperationId,
        vm: FirecrackerVm,
    ) -> std::result::Result<Ended, HandleBack<FirecrackerVm>> {
        let _ = op;
        let inner = Arc::clone(&vm.inner);
        if let Some(status) = inner.process.exit().status() {
            // A VMM that `end` signalled and that died of it exited as asked; any other exit
            // says why in its log.
            if !(inner.signalled() && status == ExitStatus::KILLED) {
                warn_tail(
                    &inner.backend_id.to_string(),
                    &format!("a kill found that the VMM {status}"),
                    &inner.run_dir.vmm_log(),
                );
            }
            self.release(&inner);
            return Ok(Ended {
                status,
                already_exited: true,
            });
        }
        if let Err(error) = inner.signal()
            && inner.process.exit().status().is_none()
        {
            return Err(HandleBack::keep(
                vm,
                host_error("kill", Disposition::StillRunning, "send SIGKILL", error),
            ));
        }
        match inner.process.exit().wait(self.config.timeouts.kill_exit) {
            Some(status) => {
                self.release(&inner);
                Ok(Ended {
                    status,
                    already_exited: false,
                })
            }
            None => Err(HandleBack::keep(
                vm,
                DriverError::failed(
                    "kill",
                    Disposition::StillRunning,
                    "the VMM survived SIGKILL past the exit bound",
                ),
            )),
        }
    }

    fn snapshot(
        &self,
        op: OperationId,
        vm: &FirecrackerVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.capture(op, &vm.inner, &request, CaptureForm::Resumes)
    }

    fn checkpoint(
        &self,
        op: OperationId,
        vm: &FirecrackerVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.capture(op, &vm.inner, &request, CaptureForm::Ends)
    }

    fn checkpoint_held(
        &self,
        op: OperationId,
        vm: &FirecrackerVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.capture(op, &vm.inner, &request, CaptureForm::Held)
    }

    fn resume_held(&self, op: OperationId, vm: &FirecrackerVm, capture: &Capture) -> Result<()> {
        self.run_held_again(op, &vm.inner, capture)
    }

    fn resume_stopped(&self, op: OperationId, vm: &FirecrackerVm, dir: &Path) -> Result<()> {
        let _ = op;
        self.run_stopped_again(&vm.inner, dir)
    }

    fn checkpoint_disks(&self, op: OperationId, vm: &FirecrackerVm, dir: &Path) -> Result<()> {
        let _ = op;
        self.stop_disks(&vm.inner, dir)
    }

    fn cut_root(&self, op: OperationId, vm: &FirecrackerVm) -> Result<RootCut> {
        self.cut_root_drive(op, &vm.inner)
    }

    fn cut_disks(
        &self,
        _op: OperationId,
        vm: &FirecrackerVm,
        cuts: &[agentrun_vmm_driver::DiskCutRequest],
    ) -> Result<Vec<agentrun_vmm_driver::DiskCut>> {
        self.cut_drives("cut_disks", &vm.inner, cuts)
    }

    fn index_disks(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let _ = op;
        self.index_writable(&vm.inner)
    }

    fn checkpoint_manifest_file(&self) -> Option<&'static str> {
        Some(crate::manifest::MANIFEST_FILE)
    }

    fn describe_snapshot(&self, dir: &Path) -> Result<Option<SnapshotDescription>> {
        let Some(manifest) = CheckpointManifest::read(dir)
            .map_err(|error| backend("describe_snapshot", Disposition::NotApplied, error))?
        else {
            return Ok(None);
        };
        let description = manifest
            .description()
            .map_err(|error| backend("describe_snapshot", Disposition::NotApplied, error))?;
        Ok(Some(SnapshotDescription {
            format_key: manifest.format_key,
            description,
            template: manifest.template,
            memory_bytes: manifest.memory_size,
        }))
    }

    fn memory_image(&self, dir: &Path) -> Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        let Some(manifest) = CheckpointManifest::read(dir)
            .map_err(|error| backend("memory_image", Disposition::NotApplied, error))?
        else {
            return Ok(None);
        };
        Ok(crate::manifest::memory_image_of(&manifest))
    }

    fn memory_layers_layout(
        &self,
        dir: &Path,
    ) -> Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        let Some(manifest) = CheckpointManifest::read(dir)
            .map_err(|error| backend("memory_layers_layout", Disposition::NotApplied, error))?
        else {
            return Ok(None);
        };
        Ok(crate::manifest::memory_layers_of(&manifest))
    }

    fn memory_diff_layout(
        &self,
        dir: &Path,
    ) -> Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        let Some(manifest) = CheckpointManifest::read(dir)
            .map_err(|error| backend("memory_diff_layout", Disposition::NotApplied, error))?
        else {
            return Ok(None);
        };
        Ok(crate::manifest::memory_diff_of(&manifest))
    }

    fn memory_laid_whole(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = op;
        let mut manifest = CheckpointManifest::read(dir)
            .map_err(|error| backend("memory_laid_whole", Disposition::NotApplied, error))?
            .ok_or_else(|| {
                DriverError::unsupported(
                    "memory_laid_whole",
                    format!("{} holds no checkpoint", dir.display()),
                )
            })?;
        if crate::manifest::memory_diff_of(&manifest).is_none() {
            return Err(DriverError::unsupported(
                "memory_laid_whole",
                "the checkpoint's memory is no diff in a file of its own",
            ));
        }
        manifest.memory_form = crate::manifest::MemoryForm::Image;
        manifest
            .write(dir)
            .map_err(|error| backend("memory_laid_whole", Disposition::Indeterminate, error))
    }

    fn validate_snapshot(&self, dir: &Path) -> Result<()> {
        let manifest = CheckpointManifest::read(dir)
            .map_err(|error| DriverError::unsupported("validate_snapshot", error.to_string()))?
            .ok_or_else(|| {
                DriverError::unsupported(
                    "validate_snapshot",
                    format!("{} holds no checkpoint", dir.display()),
                )
            })?;
        if !self.format_key.reads(&manifest.format_key) {
            return Err(DriverError::unsupported(
                "validate_snapshot",
                "this node does not read the checkpoint's restore format",
            ));
        }
        if manifest.io_engine != self.config.features.io_engine {
            return Err(DriverError::unsupported(
                "validate_snapshot",
                "the checkpoint's block engine is not the node's",
            ));
        }
        let state = dir.join(&manifest.state_path);
        match fs::metadata(&state) {
            Ok(metadata) if metadata.len() == manifest.state_size => {}
            Ok(_) => {
                return Err(DriverError::unsupported(
                    "validate_snapshot",
                    "the state file's size is not the manifest's",
                ));
            }
            Err(error) => {
                return Err(DriverError::io(
                    "validate_snapshot",
                    Disposition::NotApplied,
                    error,
                ));
            }
        }
        let description = manifest
            .description()
            .map_err(|error| DriverError::unsupported("validate_snapshot", error.to_string()))?;
        let templates = self.templates.read().map_err(|_| poisoned())?;
        templates.check(&description.spec().cpu_template)
    }

    fn delete_snapshot(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = op;
        delete_checkpoint(dir)
            .map_err(|error| DriverError::io("delete_snapshot", Disposition::Indeterminate, error))
    }

    fn rebind_snapshot_template(&self, op: OperationId, dir: &Path, template: &str) -> Result<()> {
        let _ = op;
        if template.is_empty() {
            return Err(DriverError::unsupported(
                "rebind_snapshot_template",
                "an empty template reference",
            ));
        }
        let mut manifest = CheckpointManifest::read(dir)
            .map_err(|error| backend("rebind_snapshot_template", Disposition::NotApplied, error))?
            .ok_or_else(|| {
                DriverError::unsupported(
                    "rebind_snapshot_template",
                    format!("{} holds no checkpoint", dir.display()),
                )
            })?;
        manifest.template = template.to_string();
        manifest.write(dir).map_err(|error| {
            backend(
                "rebind_snapshot_template",
                Disposition::Indeterminate,
                error,
            )
        })
    }

    fn balloon(&self, op: OperationId, vm: &FirecrackerVm, request: BalloonRequest) -> Result<()> {
        let _ = op;
        let call = ApiCall::PatchBalloon(crate::api::model::BalloonUpdate {
            amount_mib: request.target_mib,
        });
        vm.inner
            .api()
            .call(&call, &[], self.config.timeouts.control)
            .map(drop)
            .map_err(|error| {
                let disposition = if error.answered() {
                    Disposition::NotApplied
                } else {
                    Disposition::Indeterminate
                };
                backend("balloon", disposition, error)
            })
    }

    fn shed(&self, op: OperationId, vm: &FirecrackerVm, request: ShedRequest) -> Result<()> {
        let _ = op;
        {
            let state = vm.inner.state.lock();
            if !state.manifest.spec.spec().free_page_hinting {
                return Err(DriverError::unsupported(
                    "shed",
                    "the VM's balloon hints no free pages",
                ));
            }
            // A restored guest's pages are its checkpoint's: no hinting reaches it. One restored
            // from a local image is recorded as a booted guest over that image.
            if state.manifest.memory != MemoryState::BOOTED {
                return Err(DriverError::unsupported(
                    "shed",
                    "a guest whose memory stands on an image takes no hinting run",
                ));
            }
            if state.phase != Phase::Running {
                return Err(DriverError::failed(
                    "shed",
                    Disposition::NotApplied,
                    "the guest's vCPUs do not run",
                ));
            }
        }
        let calls = crate::hinting::ApiHinting {
            api: vm.inner.api(),
            bound: self.config.timeouts.control,
        };
        crate::hinting::run(&calls, request.deadline, crate::hinting::HINTING_POLL)
    }

    fn resize(
        &self,
        op: OperationId,
        vm: &FirecrackerVm,
        request: ResizeRequest,
    ) -> Result<Resized> {
        self.resize_vm(op, &vm.inner, request)
    }

    fn takes_rounds(&self, vm: &FirecrackerVm) -> bool {
        let state = vm.inner.state.lock();
        self.config.features.rounds
            && state.manifest.track_dirty_pages == Some(true)
            && !state.rounds.failed
            && !state.rounds.unsettled
    }

    fn take_round(
        &self,
        op: OperationId,
        vm: &FirecrackerVm,
        request: RoundRequest<'_>,
    ) -> Result<Round> {
        if !self.takes_rounds(vm) {
            return Err(DriverError::unsupported(
                "take_round",
                "the VM takes no rounds",
            ));
        }
        self.harvest_round(op, &vm.inner, &request)
    }

    fn give_back_rounds(&self, op: OperationId, vm: &FirecrackerVm) -> Result<()> {
        let _ = op;
        let inner = &vm.inner;
        let mut state = inner.state.lock();
        self.give_back_journal(inner, &mut state, "give_back_rounds")
    }

    fn discover(&self) -> Result<Discovery> {
        let entries = scan_run_dirs(&self.config.system_dir.join(VMS_DIR), API_SOCKET, &|id| {
            self.host.in_leaf(id)
        })
        .map_err(|error| DriverError::io("discover", Disposition::NotApplied, error))?;
        classify(entries, &self.config.owner_key, self.host.view())
    }

    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<FirecrackerVm> {
        check_adoption(found, &self.config.owner_key, expect, self.host.view())?;
        let run_dir = agentrun_vmm_driver::jail::run_dir::RunDir::new(
            &self.config.system_dir,
            found.backend_id,
        );
        let adopted = self.host.adopt(&found.manifest, &run_dir)?;
        let manifest = found.manifest.clone();
        let spec = manifest.spec.spec();
        let memory_max_bytes = self
            .config
            .overhead
            .memory_max_bytes(spec.size.mem_mib(), spec.size.vcpus());
        let share = owed_share(spec.priority, spec.size.vcpus());
        let cap = spec.boot.resizable().then(|| spec.size.vcpus());
        let api = ApiClient::new(run_dir.api_socket());
        let journal = match read_journal(run_dir.path()) {
            Err(error) if !expect.to_end => {
                return Err(DriverError::io("adopt", Disposition::NotApplied, error));
            }
            journal => journal.unwrap_or_default(),
        };
        // A VM with no writer reached its VMM's own directory, which an adoption does not find.
        let delta_dir = chain_dir(&manifest.spec);
        let inner = Arc::new(VmInner {
            backend_id: found.backend_id,
            run_dir,
            leaf: adopted.leaf,
            process: adopted.process,
            memory_max: adopted.memory_max,
            account: adopted.account,
            delta_dir,
            api: Mutex::new(api),
            state: Mutex::new(VmState {
                manifest,
                phase: Phase::Running,
                memory_max_bytes,
                raised_for: None,
                rounds: Rounds {
                    taken: u32::try_from(journal.len()).unwrap_or(u32::MAX),
                    journal,
                    ..Rounds::default()
                },
                held: None,
                captured: false,
                saved_limits: None,
                unanswered: false,
                advised_random: false,
                devices: Vec::new(),
                mapped_layers: None,
                loaded: None,
            }),
            released: std::sync::atomic::AtomicBool::new(false),
            signalled: std::sync::atomic::AtomicBool::new(false),
        });
        let phase = match self.instance_state(&inner).as_deref() {
            Some(InstanceInfo::RUNNING) => Phase::Running,
            Some(InstanceInfo::PAUSED) => Phase::Suspended,
            // Its guest is of no account any more, and its API may be what hangs.
            _ if expect.to_end => Phase::Running,
            Some(other) => {
                return Err(DriverError::AdoptionRefused {
                    backend_id: found.backend_id.to_string(),
                    reason: format!("the VMM reports {other:?}"),
                    location: snafu::location!(),
                });
            }
            // A busy or a stopped API thread proves nothing of the guest.
            None => {
                return Err(DriverError::failed(
                    "adopt",
                    Disposition::NotApplied,
                    "the VMM does not answer its API",
                ));
            }
        };
        if expect.to_end {
            inner.state.lock().phase = phase;
            return Ok(FirecrackerVm { inner });
        }
        {
            let mut state = inner.state.lock();
            state.phase = phase;
            // A whole set a dead control process left is kept.
            self.settle_rounds(&inner, &mut state, "adopt")?;
        }
        // The cap is put back to the size the manifest records: a control process that ended
        // between a cap's write and the record of its size left a cap of another size. A cap
        // that cannot be written is logged and the VM is adopted.
        if let Some(vcpus) = cap
            && let Err(error) = self.host.set_vcpu_cap(&inner.leaf, vcpus)
        {
            tracing::warn!(backend_id = %inner.backend_id, %error, vcpus, "an adopted VM's vCPU cap was not written");
        }
        self.host.leaves().adopt_share(inner.leaf.clone(), share);
        // A cut that the dead control process left half made is finished or taken back now; one
        // that nobody can tell of is asked again before the VM's next cut, which it refuses.
        let description = inner.state.lock().manifest.spec.clone();
        let _ = self.settle_drives(&inner, &description, "adopt");
        Ok(FirecrackerVm { inner })
    }

    fn tap_queues(&self, vm: &FirecrackerVm) -> Result<Vec<OwnedFd>> {
        let numbers = vm.inner.state.lock().manifest.tap_queue_fds.clone();
        numbers
            .into_iter()
            .map(|number| {
                vm.inner
                    .process
                    .take_fd(number)
                    .map_err(|error| DriverError::io("tap_queues", Disposition::NotApplied, error))
            })
            .collect()
    }

    fn end_nameless(&self, backend_id: BackendId) -> Result<()> {
        self.host.end_nameless(backend_id)
    }

    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        let found = self.discover()?;
        self.host.reclaim(&found.pool_leftovers)
    }

    fn take_process(
        &self,
        op: OperationId,
        shape: agentrun_vmm_ir::JailShape,
        taps: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> Result<Option<BackendId>> {
        let _ = op;
        let launched = self.host.launch(LaunchRequest {
            shape,
            tap_queues: taps.to_vec(),
            chain_dir: None,
            deadline,
        })?;
        // A host that keeps no directory of a process's own has nothing to lay out in.
        if launched.own_dirs.is_empty() {
            self.end_unused(launched);
            return Ok(None);
        }
        let backend_id = launched.backend_id;
        self.taken.lock().insert(backend_id, launched);
        Ok(Some(backend_id))
    }

    fn give_back_process(&self, op: OperationId, backend_id: BackendId) -> GivenBack {
        let _ = op;
        let unit = self.taken.lock().remove(&backend_id);
        match unit.map(|unit| self.end_unused(unit)) {
            None => GivenBack::Claimed,
            Some(true) => GivenBack::Ended,
            Some(false) => GivenBack::Ending,
        }
    }

    fn set_slot_source(&self, source: Arc<dyn agentrun_vmm_driver::SlotSource>) {
        self.host.set_slot_source(source);
    }

    fn end_pool(&self) {
        self.host.end_stock();
    }

    fn claim_pooled(
        &self,
        op: OperationId,
        shape: agentrun_vmm_ir::JailShape,
        take: &dyn Fn(u64) -> bool,
    ) -> Option<BackendId> {
        let _ = op;
        let mut unit = self.host.claim_jailed(shape)?;
        let Some(token) = unit.slot else {
            self.end_unused(unit);
            return None;
        };
        // A host that keeps no directory of a process's own has nothing to lay out in; a run
        // that refuses the slot (it holds one already) sends the process back, its slot with it.
        if unit.own_dirs.is_empty() || !take(token) {
            self.end_unused(unit);
            return None;
        }
        // The slot is the run's now: the process's end gives it back through its run.
        unit.slot = None;
        let backend_id = unit.backend_id;
        self.taken.lock().insert(backend_id, unit);
        Some(backend_id)
    }

    fn begin_hot_work(&self) {
        self.host.begin_hot_work();
    }

    fn end_hot_work(&self) {
        self.host.end_hot_work();
    }

    fn start_pool_refill(&self) -> Result<()> {
        self.host.start_refill()
    }
}

fn description_limits(manifest: &OwnerManifest) -> agentrun_domain::SandboxLimits {
    manifest.spec.spec().limits
}

/// Removes the files a capture wrote into a checkpoint directory; files that are gone are fine.
pub(crate) fn delete_checkpoint(dir: &Path) -> io::Result<()> {
    for name in [
        crate::manifest::MANIFEST_FILE,
        crate::manifest::STATE_FILE,
        crate::manifest::MEMORY_FILE,
    ] {
        match fs::remove_file(dir.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
