//! The Cloud Hypervisor driver: the driver interface over the VMM's API, its processes and its
//! host.
//!
//! | Operation | Calls |
//! |---|---|
//! | Boot | Raise `memory.max`; a resizable VM's `cpu.max` and `vm.vcpu-cgroup`; the drive links; the owner manifest; `vm.create`; `vm.add-net` for each NIC with its TAP queues; `vm.boot`; the sockets moved |
//! | Restore | As a boot to the owner manifest; the checkpoint staged; `vm.memory-read-advice` in a burst; `vm.restore` with the NIC queues, the run table, the layers and the pagemap; the sockets moved; `vm.add-fs` for each filesystem. The guest runs at `vm.resume` |
//! | Pause, resume | `vm.pause` (on failure `vm.info` must read Paused); `vm.resume` |
//! | Capture | `vm.pause`; `vm.snapshot` into `capture/` of the VM's delta directory, lent to the VMM's account for the request, its files then moved into the checkpoint; `vm.local-cow-update` per writable drive; `vm.written-pages` where it applies; `vm.resume` unless held |
//! | Rounds | `vm.memory-round {take}` (the first with the pagemap of a cold guest) into a new set of the VM's journal, each run then copied out of the VMM's memory; a held capture after rounds takes the last set into its diff before `vm.snapshot` at offset 0; `vm.memory-round {give_back}` for each held set |
//! | Resize | `memory.max`, `cpu.max` and the weight; `vm.resize {desired_ram}` and `vm.info` polled; `vm.rate-limit` |
//! | Resize proofs (node start) | vCPU: no call. Memory, in a VMM spawned as a fixed VM's: `vm.create` (no disk), `vm.boot`, `vm.resize` up one step and `vm.info` polled, `vm.resize` back and `vm.info` polled; `SIGKILL` |
//! | Devices | `vm.add-fs`; `vm.remove-device` (a 404 counts as done) and `vm.info` polled |
//! | End | `SIGKILL`; there is no shutdown call |

use std::fs;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, BackendKind, OperationId};
use agentrun_telemetry::FailureTracker;
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet, derived_set, qualify};
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, check_adoption, classify, remove_run_dir,
    scan_run_dirs, write_owner_manifest,
};
use agentrun_vmm_driver::jail::account::{AccountConfig, share_file};
use agentrun_vmm_driver::jail::capture_dir::{self, CAPTURE_DIR};
use agentrun_vmm_driver::jail::cgroup::{
    CgroupLeaf, LeafKeeper, ShareSchedule, left_by_others, owed_share,
};
use agentrun_vmm_driver::jail::device_nodes::give_served_devices;
use agentrun_vmm_driver::jail::priority::{POOL_OOM_SCORE_ADJ, Priority};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR, VSOCK_SOCKET};
use agentrun_vmm_driver::pool::{HotPace, POOL_MARKER_FILE, PoolMarker, ProcessPool};
use agentrun_vmm_driver::spawn::{SpawnDiagnostics, spawn_wait_error, wait_for_api_socket};
use agentrun_vmm_driver::timeouts::CHECKPOINT_SURVIVOR_LOG_EVERY;
use agentrun_vmm_driver::validate::{check_description, check_restore};
use agentrun_vmm_driver::vmm_log::{VMM_LOG_FILE, warn_tail};
use agentrun_vmm_driver::{
    BalloonRequest, BootLine, Capture, CaptureForm, CaptureRequest, Checkpointed, CreateRequest,
    Driver, DriverError, Ended, ExitStatus, ExitWatch, HandleBack, MemoryForm, MemoryImageLayout,
    MetricSample, ProbeLine, ProbeReport, ResizeRequest, Resized, RestoreRequest, Result, Round,
    RoundRequest, ShedRequest, SnapshotDescription, StartRequest, StartStep, StepLaps, UsageRead,
    VmShape,
};
use agentrun_vmm_ir::{
    CapabilityMatrix, FsAttachment, GuestOs, HostPath, JailNetwork, JailShape, MemoryState,
    OwnerManifest, RestoreFormatKey, VmDescription,
};
use parking_lot::Mutex;

use crate::advice::{METRICS, ReadAdvice};
use crate::api::ApiClient;
use crate::api::endpoint;
use crate::api::model::{
    CreateVmAheadBody, FsConfig, MemoryReadAdviceBody, PciDeviceInfo, ReadAdvice as Advice,
    RemoveDeviceBody, ResizeBody, ThreadsAhead, VmInfo, VmState, VmmPing,
};
use crate::config::CloudHypervisorConfig;
use crate::error::ChError;
use crate::host::{ChHost, LeafControl, SpawnRequest, Spawned};
use crate::spawn::{
    POINTER_SOCKET, VmmCommand, delta_dirs, descriptor_plan, own_delta_dir, plan_ruleset,
    staged_api_socket, staged_pointer_socket, staged_vsock_socket,
};
use crate::translate::{self, DesktopDevices, Translation};
use crate::vm::{ChVm, VmPhase, VmRecord};

/// The owner manifest schema this driver writes.
pub const OWNER_MANIFEST_VERSION: u32 = 9;

/// How often a hot-unplug's removal is polled.
pub const REMOVAL_POLL: Duration = Duration::from_millis(5);

/// A VMM process taken for a VM: its backend ID, run directory, leaf and process.
#[derive(Debug)]
pub(crate) struct Taken {
    pub(crate) backend_id: BackendId,
    pub(crate) run_dir: RunDir,
    pub(crate) spawned: Spawned,
    /// The API socket's path now: in `vmm/` until it is moved.
    pub(crate) api: ApiClient,
    /// Whether the VMM came from the stock, prepared ahead.
    pub(crate) stocked: bool,
    /// The delta directories its spawn made of its own (`vms/<backend id>` of each delta root),
    /// which go with it until a start claims it and keeps the one its VM is laid out in.
    pub(crate) own_dirs: Vec<PathBuf>,
    /// A copy of the VMM's KVM VM descriptor, taken at a stock's build.
    pub(crate) kvm_vm: Option<OwnedFd>,
}

/// What the driver shares with its background threads.
#[derive(Debug)]
pub(crate) struct Inner {
    pub(crate) config: CloudHypervisorConfig,
    pub(crate) host: Arc<dyn ChHost>,
    pub(crate) matrix: CapabilityMatrix,
    pub(crate) format_key: RestoreFormatKey,
    pub(crate) templates: RwLock<CpuTemplateSet>,
    pub(crate) sequence: Arc<AtomicU64>,
    /// The ready leaves and the retired ones, kept on a thread of their own (`ch-leaves`).
    pub(crate) keeper: Arc<LeafKeeper<CgroupLeaf>>,
    pub(crate) advice: ReadAdvice,
    /// The read-ahead of the flat memory images restores map.
    pub(crate) read_ahead: agentrun_vmm_driver::read_ahead::ReadAhead,
    pub(crate) shares: Mutex<ShareSchedule<BackendId>>,
    pub(crate) leaves: Mutex<Vec<(BackendId, Arc<dyn LeafControl>)>>,
    pub(crate) pool: Mutex<ProcessPool<Taken>>,
    /// The data runs of the memory files restores map, found once per file.
    pub(crate) data_runs: agentrun_vmm_driver::data_runs::DataRunCache,
    /// Closes the KVM VMs released VMMs held.
    pub(crate) closer: crate::kvm_vm::VmCloser,
    /// The VMMs starts took before laying their disks out, until each start's create or restore
    /// claims its own.
    pub(crate) taken: Mutex<Vec<Taken>>,
    pub(crate) refilling: AtomicBool,
    pub(crate) stopping: AtomicBool,
    pub(crate) survivors: FailureTracker,
    /// What the node's start-up proofs proved: the settings' until they answer.
    pub(crate) proofs: RwLock<agentrun_vmm_ir::HostProofs>,
}

/// The Cloud Hypervisor driver.
#[derive(Debug, Clone)]
pub struct CloudHypervisorDriver {
    pub(crate) inner: Arc<Inner>,
}

/// The shape every stocked VMM has: no jail, no resizable share.
pub const STOCK_SHAPE: JailShape = JailShape::new(JailNetwork::Isolated, false);

impl CloudHypervisorDriver {
    /// A driver over `host`. The settings are checked first: a PVM host is refused `host.virt`,
    /// a binary that lacks a required feature is refused.
    pub fn new(config: CloudHypervisorConfig, host: Arc<dyn ChHost>) -> Result<Self> {
        config.check()?;
        // The profile directory exists before any VMM is spawned: a ruleset grants only what
        // exists at its spawn, and a stocked VMM may restore under a profile written after it.
        if let Some(dir) = &config.cpu_profile_dir {
            crate::cpu_profile::prepare_directory(dir).map_err(|error| {
                DriverError::io(
                    "make the CPU profile directory",
                    Disposition::NotApplied,
                    error,
                )
            })?;
        }
        let format_key =
            RestoreFormatKey::cloud_hypervisor(config.kvm_abi, config.binary_version.line)
                .map_err(|error| {
                    DriverError::unsupported("the restore format key", error.to_string())
                })?;
        let mut matrix = CapabilityMatrix::cloud_hypervisor();
        matrix.guest_systems.retain(|os| match os {
            GuestOs::Linux => true,
            GuestOs::Windows => config.firmware.is_some(),
            GuestOs::Macos => {
                config.firmware.is_some() && config.desktop.is_some() && config.tsc_control
            }
            GuestOs::Android => false,
        });
        let mut pool = ProcessPool::new(config.pool, &[STOCK_SHAPE], Instant::now())?;
        // A stocked VMM's build shares no lock with a start, only the CPUs: the refill builds
        // on the CPUs hot work leaves.
        pool.pace_hot_work(HotPace::FreeCpus(
            std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
        ));
        let templates = derived_set(&config.host_cpu_identity);
        let sequence = Arc::new(AtomicU64::new(1));
        let keeper = {
            let sequence = Arc::clone(&sequence);
            let start = config.backend_start;
            let cgroups = config.cgroups.clone();
            let maker = Arc::clone(&host);
            let remover = Arc::clone(&host);
            // A ready leaf is named by the backend ID minted when it is made, and is plain.
            LeafKeeper::new(
                config.ready_leaves,
                Box::new(move || {
                    let id = mint_id(&sequence, start).map_err(std::io::Error::other)?;
                    let leaf = cgroups.leaf(id);
                    maker.make_leaf(&leaf)?;
                    Ok((id, leaf))
                }),
                Box::new(move |leaf: &CgroupLeaf| remover.remove_leaf(leaf)),
            )
        };
        Ok(CloudHypervisorDriver {
            inner: Arc::new(Inner {
                proofs: RwLock::new(config.proofs),
                advice: ReadAdvice::new(config.burst_restores_at),
                read_ahead: agentrun_vmm_driver::read_ahead::ReadAhead::new(
                    config.burst_restores_at,
                ),
                config,
                host,
                matrix,
                format_key,
                templates: RwLock::new(templates),
                sequence,
                keeper,
                shares: Mutex::new(ShareSchedule::default()),
                leaves: Mutex::new(Vec::new()),
                pool: Mutex::new(pool),
                data_runs: agentrun_vmm_driver::data_runs::DataRunCache::new(
                    crate::restore::find_extents,
                ),
                closer: crate::kvm_vm::VmCloser::default(),
                taken: Mutex::new(Vec::new()),
                refilling: AtomicBool::new(false),
                stopping: AtomicBool::new(false),
                survivors: FailureTracker::new(
                    "a VMM alive after its checkpoint's SIGKILL",
                    CHECKPOINT_SURVIVOR_LOG_EVERY,
                ),
            }),
        })
    }

    /// The settings.
    pub fn config(&self) -> &CloudHypervisorConfig {
        &self.inner.config
    }

    /// The CPU templates the node runs under.
    pub fn templates(&self) -> CpuTemplateSet {
        self.inner.templates()
    }

    /// Writes every CPU share due now and tells each due VMM `normal`: the work of the node's
    /// pool thread, off every create's path.
    pub fn housekeep(&self, now: Instant) {
        self.inner.housekeep(now);
    }

    /// Stops the background refill, and ends every stocked VMM and every VMM a start took and
    /// has not claimed; the leaf keeper stops after them and removes what it holds.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::Release);
        let mut drained = self.inner.pool.lock().drain();
        drained.append(&mut self.inner.taken.lock());
        self.inner.end_units(drained);
        self.inner.keeper.stop();
        self.inner.keeper.drain();
    }

    /// One pass of the leaf keeper on the calling thread: at most one removal of a retired
    /// leaf, then at most one make.
    pub fn leaf_pass(&self) -> bool {
        self.inner.keeper.run_pass()
    }

    /// The ready leaves.
    pub fn ready_leaves(&self) -> usize {
        self.inner.keeper.ready()
    }

    /// The leaves waiting for removal.
    pub fn retired_leaves(&self) -> usize {
        self.inner.keeper.retired()
    }

    /// The ready stocked VMMs.
    pub fn stock_ready(&self) -> usize {
        self.inner.pool.lock().ready(STOCK_SHAPE)
    }

    /// Builds stocked VMMs now, on this thread, up to the pool's deficit; answers how many were
    /// built.
    pub fn refill_once(&self) -> usize {
        self.inner.refill_once()
    }
}

impl Inner {
    pub(crate) fn templates(&self) -> CpuTemplateSet {
        match self.templates.read() {
            Ok(set) => set.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn mint(&self) -> Result<BackendId> {
        mint_id(&self.sequence, self.config.backend_start)
    }

    /// Retires the leaves another start of this backend left that no run directory names:
    /// recovery has removed the run directories of gone VMMs by now, and discovery adopts the
    /// rest.
    fn retire_leftover_leaves(&self) {
        let names = match self.config.cgroups.leaf_names() {
            Ok(names) => names,
            Err(error) => {
                tracing::warn!(%error, "the leaves a previous process left cannot be listed");
                return;
            }
        };
        let left = left_by_others(
            &names,
            BackendKind::CloudHypervisor,
            self.config.backend_start,
            |id| self.run_dir(id).path().exists(),
        );
        self.keeper
            .retire_left(left.into_iter().map(|id| self.leaf(id)).collect());
    }

    pub(crate) fn run_dir(&self, backend_id: BackendId) -> RunDir {
        RunDir::new(&self.config.system_dir, backend_id)
    }

    pub(crate) fn leaf(&self, backend_id: BackendId) -> CgroupLeaf {
        self.config.cgroups.leaf(backend_id)
    }

    // ---- the spawn

    /// Spawns a VMM and waits for its API socket. An inline spawn (a start's) takes a ready
    /// leaf and the backend ID it is named by where the keeper has one; a stock's build and a
    /// proof make their own. Its delta directories are the VM's chain directory `chain_dir`
    /// where the spawn knows its VM, else its own in every delta root, made here; each gets its
    /// `capture/`. A failure ends what it spawned, removes its directories and retires its leaf
    /// (never reused): `not_applied`, retryable after the time waited.
    pub(crate) fn spawn(
        &self,
        resizable: bool,
        chain_dir: Option<&Path>,
        inline: bool,
    ) -> Result<Taken> {
        let ready = if inline { self.keeper.take() } else { None };
        let ready_leaf = ready.is_some();
        let (backend_id, leaf) = match ready {
            Some(ready) => ready,
            None => {
                let backend_id = self.mint()?;
                (backend_id, self.leaf(backend_id))
            }
        };
        let run_dir = self.run_dir(backend_id);
        let not_applied =
            |error| DriverError::io("the VMM's spawn", Disposition::NotApplied, error);
        let delta_dirs = delta_dirs(&self.config.ruleset, backend_id, chain_dir);
        let own_dirs = if chain_dir.is_some() {
            Vec::new()
        } else {
            delta_dirs.clone()
        };
        let undo = || {
            let _ = run_dir.remove();
            remove_own_dirs(&own_dirs);
        };
        // A ready leaf the spawn never reached goes back to no one: retired, as every leaf a
        // failed spawn held.
        let retire = |killed: bool| self.keeper.retire(leaf.clone(), killed);
        // The ruleset grants only what exists at the spawn: the run directory, and each delta
        // directory with its `capture/`, are made first.
        if let Err(error) = run_dir
            .create(None)
            .and_then(|()| make_delta_dirs(&delta_dirs, chain_dir.is_none()))
        {
            undo();
            if ready_leaf {
                retire(false);
            }
            return Err(not_applied(error));
        }
        let planned = match plan_ruleset(
            &self.config.ruleset,
            &run_dir,
            &delta_dirs,
            self.config.cpu_profile_dir.as_deref(),
        )
        .and_then(|planned| {
            descriptor_plan(self.config.max_sandbox_connections).map(|plan| (planned, plan))
        }) {
            Ok(planned) => planned,
            Err(error) => {
                undo();
                if ready_leaf {
                    retire(false);
                }
                return Err(error);
            }
        };
        let (ruleset, descriptors) = planned;
        let command = VmmCommand::new(&self.config.binary, &run_dir);
        let started = Instant::now();
        let spawned = match self.host.spawn(&SpawnRequest {
            backend_id,
            run_dir: &run_dir,
            leaf: &leaf,
            resizable,
            ready: ready_leaf,
            command: &command,
            ruleset: &ruleset.plan,
            make_dirs: &ruleset.make_dirs,
            account: self.config.account,
            nofile: descriptors.nofile,
        }) {
            Ok(spawned) => spawned,
            Err(error) => {
                undo();
                retire(false);
                return Err(DriverError::retry_after(
                    "the VMM's spawn",
                    Duration::from_millis(1),
                    format!("the VMM could not be spawned: {error}"),
                ));
            }
        };
        let socket = staged_api_socket(&run_dir);
        let exit = spawned.process.exit();
        if let Err(error) = wait_for_api_socket(
            &socket,
            started,
            self.config.timeouts.api_ready,
            spawned.process.exit_fd(),
            || exit.status(),
        ) {
            let diagnostics = SpawnDiagnostics::collect(
                spawned.process.pid(),
                Some(leaf.path()),
                Some(&run_dir.vmm_dir().join(VMM_LOG_FILE)),
            );
            let _ = spawned.process.kill();
            let exited = exit.wait(self.config.timeouts.kill_exit).is_some();
            undo();
            retire(!exited);
            return Err(spawn_wait_error(error, &diagnostics));
        }
        Ok(Taken {
            backend_id,
            run_dir,
            spawned,
            api: ApiClient::new(socket),
            stocked: false,
            own_dirs,
            kvm_vm: None,
        })
    }

    /// Takes a VMM for a start before its disks are laid out: a stocked one for a fixed VM
    /// where the stock has one, else one spawned now, either with its own directory in every
    /// delta root, where the start lays its VM out. None where the node names no delta root.
    pub(crate) fn take_process(&self, shape: JailShape) -> Result<Option<BackendId>> {
        if self.config.ruleset.delta_roots.is_empty() {
            return Ok(None);
        }
        let mut stocked = None;
        if !shape.resizable {
            let take = self.pool.lock().take(STOCK_SHAPE, Instant::now());
            if let agentrun_vmm_driver::pool::Take::Slot(taken) = take {
                // A stocked VMM that died while it waited is ended and the take spawns inline.
                if taken.spawned.process.exit().status().is_none() {
                    let _ = fs::remove_file(taken.run_dir.pool_marker());
                    stocked = Some(taken);
                } else {
                    self.end_units(vec![taken]);
                }
            }
        }
        let taken = match stocked {
            Some(taken) => taken,
            None => self.spawn(shape.resizable, None, true)?,
        };
        let backend_id = taken.backend_id;
        self.taken.lock().push(taken);
        Ok(Some(backend_id))
    }

    /// Ends a VMM a start took and started no VM in: its directories go.
    pub(crate) fn give_back_process(&self, backend_id: BackendId) {
        let taken = {
            let mut taken = self.taken.lock();
            taken
                .iter()
                .position(|unit| unit.backend_id == backend_id)
                .map(|at| taken.swap_remove(at))
        };
        if let Some(unit) = taken {
            self.end_units(vec![unit]);
        }
    }

    /// Takes the VMM for a VM's start: the one the start took before it laid its disks out
    /// (`process`), else one spawned now for the VM's chain directory (never a stocked one:
    /// its ruleset reaches no VM laid out elsewhere). Either is given the VM's chain and the
    /// nodes of the served devices it stands on ([`Inner::give_vm`]); a VMM that cannot be is
    /// ended.
    pub(crate) fn take(
        &self,
        description: &VmDescription,
        process: Option<BackendId>,
    ) -> Result<Taken> {
        let taken = match process {
            Some(backend_id) => self.claim(backend_id, description)?,
            None => {
                let mut taken = self.spawn(
                    description.spec().boot.resizable(),
                    delta_dir_of(description).as_deref(),
                    true,
                )?;
                // A VM with no writer has no chain directory: its VMM's own directory of the
                // first root is its delta directory, the VM's from now on.
                keep_own_dir(&mut taken, 0);
                taken
            }
        };
        if let Err(error) = self.give_vm(description, &taken) {
            self.end_units(vec![taken]);
            return Err(error);
        }
        Ok(taken)
    }

    /// Claims the VMM a start took, whose VM is laid out in one of its own directories: that
    /// one stays the VM's (the node removes it with the VM), the others go. A VM laid out
    /// anywhere else is refused, and the VMM ends.
    fn claim(&self, backend_id: BackendId, description: &VmDescription) -> Result<Taken> {
        let taken = {
            let mut taken = self.taken.lock();
            taken
                .iter()
                .position(|unit| unit.backend_id == backend_id)
                .map(|at| taken.swap_remove(at))
        };
        let Some(mut taken) = taken else {
            return Err(DriverError::failed(
                "start",
                Disposition::NotApplied,
                format!("the start's process {backend_id} was not taken"),
            ));
        };
        let kept = match delta_dir_of(description) {
            Some(dir) => taken.own_dirs.iter().position(|own| same_dir(own, &dir)),
            None => (!taken.own_dirs.is_empty()).then_some(0),
        };
        let Some(kept) = kept else {
            self.end_units(vec![taken]);
            return Err(DriverError::failed(
                "start",
                Disposition::NotApplied,
                format!("the VM is not laid out in a directory of its process {backend_id}"),
            ));
        };
        keep_own_dir(&mut taken, kept);
        Ok(taken)
    }

    /// The VM's delta directory: its writers' directory, else the VMM's own directory of a
    /// delta root where it has one. Its `capture/` is where the VMM makes a capture's files, and
    /// a restore stages its checkpoint in it.
    pub(crate) fn vm_delta_dir(
        &self,
        backend_id: BackendId,
        description: &VmDescription,
    ) -> Option<PathBuf> {
        delta_dir_of(description).or_else(|| {
            self.config
                .ruleset
                .delta_roots
                .iter()
                .map(|root| own_delta_dir(root, backend_id))
                .find(|dir| dir.is_dir())
        })
    }

    /// Gives the VMM of `taken` what it opens of `description`'s VM, where this process runs as
    /// root: the chain's writers and sealed deltas, and each served device's alias made a node
    /// of the device, read by every VMM's group.
    fn give_vm(&self, description: &VmDescription, taken: &Taken) -> Result<()> {
        give_chain(
            &self.config.account,
            description,
            taken.spawned.process.pid(),
        )?;
        if !rustix::process::geteuid().is_root() {
            return Ok(());
        }
        let Some(dir) = self.vm_delta_dir(taken.backend_id, description) else {
            return Ok(());
        };
        give_served_devices(&dir, self.config.account.group_gid)
            .map_err(|error| DriverError::io("create", Disposition::NotApplied, error))
    }

    /// Ends units together: every end starts before any wait. A unit's own delta directories
    /// go with it, and its held KVM VM goes to a closer thread, exited or not.
    pub(crate) fn end_units(&self, units: Vec<Taken>) {
        for unit in &units {
            let _ = unit.spawned.process.kill();
        }
        for unit in units {
            let exited = unit
                .spawned
                .process
                .exit()
                .wait(self.config.timeouts.kill_exit)
                .is_some();
            if exited {
                let _ = unit.run_dir.remove();
                remove_own_dirs(&unit.own_dirs);
            }
            // A leaf whose process's exit was not seen has 5 s to empty.
            self.keeper.retire(self.leaf(unit.backend_id), !exited);
            if let Some(held) = unit.kvm_vm {
                self.closer.close(held);
            }
        }
    }

    /// Ends a VMM a start abandons: `not_applied` where its directory went (its own delta
    /// directories go with it), `gone` where the directory stays, `indeterminate` where the
    /// process survives.
    pub(crate) fn abandon(
        &self,
        taken: Taken,
        operation: &'static str,
        cause: DriverError,
    ) -> DriverError {
        let id = taken.backend_id.to_string();
        for log in [
            taken.run_dir.vmm_log(),
            taken.run_dir.vmm_dir().join(VMM_LOG_FILE),
        ] {
            if log.exists() {
                warn_tail(&id, "a start the node abandoned", &log);
            }
        }
        let _ = taken.spawned.process.kill();
        let exited = taken
            .spawned
            .process
            .exit()
            .wait(self.config.timeouts.kill_exit)
            .is_some();
        self.shares.lock().ended(&taken.backend_id);
        let disposition = if !exited {
            Disposition::Indeterminate
        } else if taken.run_dir.remove().is_ok() {
            self.keeper.retire(self.leaf(taken.backend_id), false);
            remove_own_dirs(&taken.own_dirs);
            Disposition::NotApplied
        } else {
            Disposition::Gone
        };
        DriverError::failed(
            operation,
            disposition,
            format!("the VMM {id} was ended: {}", with_causes(&cause)),
        )
    }

    // ---- the start, shared by a boot and a restore

    /// What every start checks before anything exists.
    pub(crate) fn preflight(&self, start: &StartRequest<'_>) -> Result<()> {
        check_description(start.description, &self.matrix, &self.proofs())?;
        start.network.check(start.description)?;
        self.templates()
            .check(&start.description.spec().cpu_template)?;
        if Instant::now() >= start.deadline {
            return Err(DriverError::failed(
                "the start",
                Disposition::NotApplied,
                "the attempt's deadline passed before the VMM was taken",
            ));
        }
        Ok(())
    }

    /// The CPU profile file of a VM's template, where one applies: none for the template derived
    /// from the host, which nothing applies.
    pub(crate) fn cpu_profile(&self, description: &VmDescription) -> Option<PathBuf> {
        let templates = self.templates();
        if templates.derived {
            return None;
        }
        self.config
            .cpu_profile_dir
            .as_ref()
            .map(|dir| crate::cpu_profile::profile_file(dir, &description.spec().cpu_template))
    }

    /// Qualifies a catalog on what the host's KVM offers, and writes the profile file of each
    /// template it qualifies.
    fn qualify_profiles(&self, catalog: &CpuTemplateCatalog) -> Result<CpuTemplateSet> {
        let refuse = |reason: String| DriverError::CpuTemplate {
            reason,
            location: snafu::location!(),
        };
        let Some(dir) = self.config.cpu_profile_dir.as_deref() else {
            return Err(refuse(
                "a catalog is configured and no CPU profile directory".to_string(),
            ));
        };
        let host = match &self.config.host_cpu {
            Some(host) => host.clone(),
            None => crate::cpu_profile::HostCpu::read().map_err(|error| {
                refuse(format!(
                    "/dev/kvm does not say what this host offers: {error}"
                ))
            })?,
        };
        let set = qualify(catalog, Some(&host.template()))?;
        let written =
            crate::cpu_profile::write_profiles(dir, &host, catalog, &set).map_err(|error| {
                DriverError::io("write the CPU profiles", Disposition::NotApplied, error)
            })?;
        for (digest, file) in set.qualified.iter().zip(&written) {
            tracing::info!(
                template = %digest,
                name = catalog.name(digest).unwrap_or_default(),
                pinned = *digest == set.pinned,
                profile = %file.display(),
                "CPU template qualified"
            );
        }
        Ok(set)
    }

    /// A macOS guest's framebuffer file.
    pub(crate) fn framebuffer(
        &self,
        taken: &Taken,
        description: &VmDescription,
    ) -> Option<PathBuf> {
        (description.spec().runtime.os == GuestOs::Macos)
            .then(|| self.desktop(&taken.run_dir, taken.backend_id))
            .flatten()
            .map(|desktop| desktop.framebuffer)
    }

    /// A handle given back as the VMM it runs on, for a start to abandon.
    pub(crate) fn taken(vm: ChVm) -> Taken {
        Taken {
            backend_id: vm.backend_id,
            run_dir: vm.run_dir,
            spawned: Spawned {
                process: vm.process,
                leaf: vm.leaf,
            },
            api: vm.api,
            stocked: false,
            own_dirs: Vec::new(),
            kvm_vm: vm.kvm_vm.into_inner(),
        }
    }

    /// Makes a macOS guest's framebuffer before its VMM maps it, and names it in the VM's run
    /// directory, where the node finds the screen; nothing for any other guest. The file goes
    /// with the run directory.
    pub(crate) fn make_framebuffer(
        &self,
        taken: &Taken,
        description: &VmDescription,
    ) -> Result<()> {
        let Some(desktop) = (description.spec().runtime.os == GuestOs::Macos)
            .then(|| self.desktop(&taken.run_dir, taken.backend_id))
            .flatten()
        else {
            return Ok(());
        };
        // The VMM's own group reads and writes it; the node, unprivileged in a test, keeps its own.
        let group = if rustix::process::geteuid().is_root() {
            Some(
                self.config
                    .account
                    .account(taken.spawned.process.pid())?
                    .gid,
            )
        } else {
            None
        };
        make_framebuffer(
            &desktop.framebuffer,
            desktop.framebuffer_bytes,
            group,
            &taken.run_dir,
        )
    }

    fn desktop(&self, run_dir: &RunDir, backend_id: BackendId) -> Option<DesktopDevices> {
        self.config.desktop.as_ref().map(|desktop| DesktopDevices {
            framebuffer: desktop.display_dir.join(format!("{backend_id}.fb")),
            framebuffer_bytes: desktop.framebuffer_bytes,
            pointer_socket: staged_pointer_socket(run_dir),
        })
    }

    pub(crate) fn translation<'a>(
        &'a self,
        taken: &Taken,
        description: &VmDescription,
        kernel: Option<&'a Path>,
        boot_args: &'a str,
        boot_line: BootLine,
        run_dir: &'a Path,
    ) -> Translation<'a> {
        Translation {
            run_dir,
            vsock_socket: staged_vsock_socket(&taken.run_dir),
            kernel: kernel.or(self.config.kernel.as_deref()),
            firmware: self.config.firmware.as_deref(),
            boot_args,
            boot_line,
            cpu_profile: self.cpu_profile(description),
            max_phys_bits: self.config.max_phys_bits,
            disk_queues: self.config.disk_queues,
            optimal_io_bytes: self.config.optimal_io_bytes(),
            guest_flush: self.config.guest_flush,
            free_page_reporting: self.config.balloon_free_page_reporting,
            desktop: (description.spec().runtime.os == GuestOs::Macos)
                .then(|| self.desktop(&taken.run_dir, taken.backend_id))
                .flatten(),
        }
    }

    /// The steps of a start between the take and the VM's configuration: the leaf's limit, the
    /// OOM score, a resizable VM's cap and its vCPU cgroup, the drive links, and the owner
    /// manifest.
    pub(crate) fn prepare(
        &self,
        taken: &Taken,
        start: &StartRequest<'_>,
        description: &VmDescription,
        memory: MemoryState,
        deadline: Instant,
    ) -> Result<OwnerManifest> {
        let spec = description.spec();
        let memory_max = self
            .config
            .overhead
            .memory_max_bytes(spec.size.mem_mib(), spec.size.vcpus());
        let leaf = &taken.spawned.leaf;
        leaf.write_memory_max(memory_max).map_err(|error| {
            DriverError::io("the leaf's memory.max", Disposition::NotApplied, error)
        })?;
        let priority = Priority::of(spec.priority, spec.size.vcpus());
        if let Some(score) = priority.oom_score_write(POOL_OOM_SCORE_ADJ) {
            taken
                .spawned
                .process
                .set_oom_score_adj(score)
                .map_err(|error| {
                    DriverError::io("the VMM's OOM score", Disposition::NotApplied, error)
                })?;
        }
        if spec.boot.resizable() {
            leaf.write_vcpu_max(spec.size.vcpus()).map_err(|error| {
                DriverError::io("the vCPU child's cpu.max", Disposition::NotApplied, error)
            })?;
            let Some(threads) = leaf.vcpu_threads() else {
                return Err(DriverError::failed(
                    "the vCPU cgroup",
                    Disposition::NotApplied,
                    "a resizable VM's leaf has no vcpus child",
                ));
            };
            taken
                .api
                .put_empty(endpoint::VCPU_CGROUP, &[threads], deadline)
                .map_err(|error| error.into_driver("the vCPU cgroup", Disposition::NotApplied))?;
        }
        for slot in translate::writable_drives(description) {
            let link = translate::drive_link(taken.run_dir.path(), &slot);
            let writer = translate::writer_of(description, &slot);
            let _ = fs::remove_file(&link);
            std::os::unix::fs::symlink(&writer, &link).map_err(|error| {
                DriverError::io("a drive's link", Disposition::NotApplied, error)
            })?;
        }
        let manifest = OwnerManifest {
            version: OWNER_MANIFEST_VERSION,
            backend_id: taken.backend_id,
            pid: taken.spawned.process.pid(),
            process_start_ticks: taken.spawned.process.start_ticks(),
            owner_lease: start.owner.clone(),
            template: start.template.to_string(),
            network_adapter_profile_version: start.network_adapter_profile_version,
            io_engine: None,
            track_dirty_pages: None,
            written_pages: None,
            spec: description.clone(),
            netns_path: HostPath::from_path(&self.config.netns_path).map_err(|error| {
                DriverError::unsupported("the owner manifest", error.to_string())
            })?,
            tap_queue_fds: Vec::new(),
            memory,
            attached_fs: description.spec().filesystems.clone(),
        };
        write_owner_manifest(taken.run_dir.path(), &manifest)?;
        self.shares
            .lock()
            .claim(taken.backend_id, priority.share, Instant::now());
        self.leaves
            .lock()
            .push((taken.backend_id, Arc::clone(&taken.spawned.leaf)));
        Ok(manifest)
    }

    /// Moves the sockets and the log the VMM made in `vmm/` into the run directory and removes
    /// `vmm/`; the API client follows its socket.
    pub(crate) fn take_sockets(&self, taken: &mut Taken, desktop: bool) -> Result<()> {
        let mut names = vec![API_SOCKET, VSOCK_SOCKET];
        if taken.run_dir.vmm_dir().join(VMM_LOG_FILE).exists() {
            names.push(VMM_LOG_FILE);
        }
        if desktop {
            names.push(POINTER_SOCKET);
        }
        taken.run_dir.take_vmm_files(&names).map_err(|error| {
            DriverError::io("the VMM's sockets", Disposition::NotApplied, error)
        })?;
        taken.api.moved(taken.run_dir.api_socket());
        Ok(())
    }

    pub(crate) fn handle(
        taken: Taken,
        manifest: OwnerManifest,
        phase: VmPhase,
        advised_random: bool,
    ) -> ChVm {
        ChVm {
            backend_id: taken.backend_id,
            run_dir: taken.run_dir,
            process: taken.spawned.process,
            leaf: taken.spawned.leaf,
            api: taken.api,
            record: Mutex::new(Box::new(VmRecord {
                manifest,
                rounds: crate::rounds::MemoryRounds::default(),
                phase,
                advised_random,
            })),
            signalled: std::sync::atomic::AtomicBool::new(false),
            kvm_vm: Mutex::new(taken.kvm_vm),
        }
    }

    // ---- create

    pub(crate) fn create(&self, request: CreateRequest<'_>) -> Result<ChVm> {
        let start = &request.start;
        let mut laps = StepLaps::start(start.steps);
        let description = start.description;
        self.preflight(start)?;
        if description.spec().runtime.boots_kernel() {
            translate::kernel_cmdline(description, request.boot_args, &request.boot_line)?;
        }
        laps.lap(StartStep::Prepare);
        let mut taken = self.take(description, start.process)?;
        let deadline = start.deadline;
        let control = self.config.timeouts.control;
        let result = (|| -> Result<OwnerManifest> {
            let manifest =
                self.prepare(&taken, start, description, MemoryState::BOOTED, deadline)?;
            laps.lap(StartStep::Claim);
            // A display device maps a file that exists, of its size.
            self.make_framebuffer(&taken, description)?;
            let run_dir = taken.run_dir.path().to_path_buf();
            let kernel = request.kernel.map(HostPath::as_path);
            let with = self.translation(
                &taken,
                description,
                kernel,
                request.boot_args,
                request.boot_line,
                &run_dir,
            );
            let config = translate::vm_config(description, &with)?;
            // The jailed VMM connects to each filesystem's socket under its own account, from
            // the create to the boot.
            let _lent = self.lend_sockets(
                taken.spawned.process.pid(),
                description
                    .spec()
                    .filesystems
                    .iter()
                    .map(|fs| fs.socket.as_path()),
                "create",
            )?;
            let bound = Instant::now() + control;
            taken
                .api
                .put(endpoint::CREATE, &config, &[], bound)
                .map_err(|error| error.into_driver("vm.create", Disposition::NotApplied))?;
            let queues: Vec<BorrowedFd<'_>> = match &start.network {
                agentrun_vmm_driver::NetworkAttachment::None => Vec::new(),
                agentrun_vmm_driver::NetworkAttachment::JailTaps { queues, .. } => {
                    queues.iter().filter_map(|q| q.fd()).collect()
                }
            };
            let mut next = 0;
            for (nic, count) in translate::nic_configs(description) {
                let fds = queues.get(next..next + count).unwrap_or(&[]);
                next += count;
                taken
                    .api
                    .put(endpoint::ADD_NET, &nic, fds, Instant::now() + control)
                    .map_err(|error| error.into_driver("vm.add-net", Disposition::NotApplied))?;
            }
            taken
                .api
                .put_empty(
                    endpoint::BOOT,
                    &[],
                    Instant::now() + self.config.timeouts.boot,
                )
                .map_err(|error| error.into_driver("vm.boot", Disposition::NotApplied))?;
            laps.lap(StartStep::Configure);
            Ok(manifest)
        })();
        let manifest = match result {
            Ok(manifest) => manifest,
            Err(error) => return Err(self.abandon(taken, "create", error)),
        };
        let desktop = description.spec().runtime.os == GuestOs::Macos;
        if let Err(error) = self.take_sockets(&mut taken, desktop) {
            return Err(self.abandon(taken, "create", error));
        }
        laps.lap(StartStep::Settle);
        Ok(Self::handle(taken, manifest, VmPhase::Running, false))
    }

    // ---- reading the VM's state after a failure

    pub(crate) fn info(&self, vm: &ChVm) -> std::result::Result<VmInfo, ChError> {
        vm.api.get(
            endpoint::INFO,
            Instant::now() + self.config.timeouts.control,
        )
    }

    /// Whether the VMM has exited.
    pub(crate) fn exited(&self, vm: &ChVm) -> bool {
        vm.process.exit().status().is_some()
    }

    /// The disposition of a failed call whose effect the VMM's state does not tell: nothing
    /// changed where the call never reached the VMM or was refused; the VM is gone where its VMM
    /// exited; otherwise only reconciliation can tell.
    pub(crate) fn failed_call(
        &self,
        vm: &ChVm,
        operation: &'static str,
        error: ChError,
    ) -> DriverError {
        let disposition = if error.changed_nothing() {
            Disposition::NotApplied
        } else if self.exited(vm) {
            Disposition::Gone
        } else {
            Disposition::Indeterminate
        };
        error.into_driver(operation, disposition)
    }

    /// A failed `vm.pause`: done only if `vm.info` reports Paused; `still_running` where it
    /// reports running; else `gone` or `indeterminate`.
    pub(crate) fn after_failed_pause(
        &self,
        vm: &ChVm,
        operation: &'static str,
        error: ChError,
    ) -> Result<()> {
        match self.info(vm) {
            Ok(info) if info.state == VmState::Paused => Ok(()),
            Ok(info) if info.state == VmState::Running => {
                Err(error.into_driver(operation, Disposition::StillRunning))
            }
            _ if self.exited(vm) => Err(error.into_driver(operation, Disposition::Gone)),
            _ => Err(error.into_driver(operation, Disposition::Indeterminate)),
        }
    }

    /// A failed `vm.resume`: done if `vm.info` reports Running; `still_running` where the VM
    /// stays paused (a handle can be bound to it again); else `gone` or `indeterminate`.
    pub(crate) fn after_failed_resume(
        &self,
        vm: &ChVm,
        operation: &'static str,
        error: ChError,
    ) -> Result<()> {
        match self.info(vm) {
            Ok(info) if info.state == VmState::Running => Ok(()),
            Ok(info) if matches!(info.state, VmState::Paused | VmState::Created) => {
                Err(error.into_driver(operation, Disposition::StillRunning))
            }
            _ if self.exited(vm) => Err(error.into_driver(operation, Disposition::Gone)),
            _ => Err(error.into_driver(operation, Disposition::Indeterminate)),
        }
    }

    pub(crate) fn pause(&self, vm: &ChVm, operation: &'static str) -> Result<()> {
        let deadline = Instant::now() + self.config.timeouts.pause_resume;
        match vm.api.put_empty(endpoint::PAUSE, &[], deadline) {
            Ok(_) => Ok(()),
            Err(error) => self.after_failed_pause(vm, operation, error),
        }
    }

    pub(crate) fn resume(&self, vm: &ChVm, operation: &'static str) -> Result<()> {
        let deadline = Instant::now() + self.config.timeouts.pause_resume;
        match vm.api.put_empty(endpoint::RESUME, &[], deadline) {
            Ok(_) => Ok(()),
            Err(error) => self.after_failed_resume(vm, operation, error),
        }
    }

    pub(crate) fn write_manifest(
        &self,
        vm: &ChVm,
        change: impl FnOnce(&mut OwnerManifest),
    ) -> Result<()> {
        let manifest = {
            let mut record = vm.record.lock();
            change(&mut record.manifest);
            record.manifest.clone()
        };
        write_owner_manifest(vm.run_dir.path(), &manifest)
    }

    /// Releases an exited VM: its run directory goes, its leaf is retired, and its held KVM VM
    /// goes to a closer thread.
    pub(crate) fn release(&self, vm: &ChVm) {
        let backend_id = vm.backend_id;
        self.shares.lock().ended(&backend_id);
        self.leaves.lock().retain(|(id, _)| *id != backend_id);
        self.advice.forget(backend_id);
        if let Err(error) = vm.run_dir.remove() {
            tracing::warn!(backend_id = %backend_id, %error, "a run directory cannot be removed");
        }
        self.keeper.retire(self.leaf(backend_id), false);
        if let Some(held) = vm.kvm_vm.lock().take() {
            self.closer.close(held);
        }
    }

    // ---- devices

    fn attach_fs(&self, vm: &ChVm, fs: &FsAttachment, socket: &Path) -> Result<()> {
        let description = vm.description();
        if description.spec().runtime.os != GuestOs::Linux {
            return Err(DriverError::unsupported(
                "attach_fs",
                "only a Linux guest mounts a filesystem device",
            ));
        }
        let shared = !description.spec().filesystems.is_empty();
        if !shared {
            return Err(DriverError::unsupported(
                "attach_fs",
                "the VM's memory is not shared, which a vhost-user device maps",
            ));
        }
        // A device attached already (a restore adds its filesystems) is not added twice.
        let attached = vm
            .record
            .lock()
            .manifest
            .attached_fs
            .iter()
            .find(|a| a.tag == fs.tag)
            .map(|a| a.socket.as_path() == socket);
        match attached {
            Some(true) => return Ok(()),
            Some(false) => {
                return Err(DriverError::unsupported(
                    "attach_fs",
                    format!("`{}` is already attached over another socket", fs.tag),
                ));
            }
            None => {}
        }
        let body = FsConfig {
            id: translate::fs_id(&fs.tag),
            tag: fs.tag.clone(),
            socket: socket.to_path_buf(),
            num_queues: fs.num_queues,
            queue_size: fs.queue_size,
        };
        let deadline = Instant::now() + self.config.timeouts.control;
        let lent = self.lend_sockets(vm.process.pid(), [socket], "attach_fs")?;
        let added = vm.api.put(endpoint::ADD_FS, &body, &[], deadline);
        drop(lent);
        match added {
            Ok(response) => {
                if !response.body.is_empty() {
                    let _: std::result::Result<PciDeviceInfo, _> =
                        serde_json::from_slice(&response.body);
                }
            }
            Err(error) => return Err(self.failed_call(vm, "attach_fs", error)),
        }
        let attached = fs.clone();
        self.write_manifest(vm, |manifest| manifest.attached_fs.push(attached))
    }

    fn detach_fs(&self, vm: &ChVm, tag: &str) -> Result<()> {
        let id = translate::fs_id(tag);
        let deadline = Instant::now() + self.config.timeouts.control;
        match vm.api.put(
            endpoint::REMOVE_DEVICE,
            &RemoveDeviceBody { id: id.clone() },
            &[],
            deadline,
        ) {
            Ok(_) => {}
            Err(error) if error.status() == Some(404) => {}
            Err(error) => return Err(self.failed_call(vm, "detach_fs", error)),
        }
        let bound = Instant::now() + self.config.timeouts.api_ready;
        loop {
            match self.info(vm) {
                Ok(info) if !info.has_device(&id) => break,
                Ok(_) => {}
                Err(error) if Instant::now() >= bound => {
                    return Err(self.failed_call(vm, "detach_fs", error));
                }
                Err(_) => {}
            }
            if Instant::now() >= bound {
                return Err(DriverError::failed(
                    "detach_fs",
                    Disposition::Indeterminate,
                    format!("the device {id} was not gone within the bound"),
                ));
            }
            std::thread::sleep(REMOVAL_POLL);
        }
        let tag = tag.to_string();
        self.write_manifest(vm, |manifest| {
            manifest.attached_fs.retain(|fs| fs.tag != tag)
        })
    }

    /// Waits until the VMM's anonymous memory holds, where the guest's balloon reports its free
    /// pages: there is no hinting to ask.
    fn shed(&self, vm: &ChVm, request: ShedRequest) -> Result<()> {
        let description = vm.description();
        let spec = description.spec();
        if !(spec.runtime.os == GuestOs::Linux
            && spec.free_page_hinting
            && self.config.balloon_free_page_reporting)
        {
            return Err(DriverError::unsupported(
                "shed",
                "the VM's balloon reports no free pages",
            ));
        }
        if vm.phase() != VmPhase::Running {
            return Err(DriverError::failed(
                "shed",
                Disposition::NotApplied,
                "the guest's vCPUs do not run",
            ));
        }
        let held = crate::shed::wait_until_held(
            || vm.leaf.anon_bytes(),
            crate::shed::HoldRule::SHED,
            request.deadline,
        )?;
        tracing::debug!(backend_id = %vm.backend_id, held, "the VMM's anonymous memory holds");
        Ok(())
    }

    fn balloon(&self, vm: &ChVm, request: BalloonRequest) -> Result<()> {
        let description = vm.description();
        let spec = description.spec();
        if !(spec.runtime.os == GuestOs::Linux
            && spec.free_page_hinting
            && self.config.balloon_free_page_reporting)
        {
            return Err(DriverError::unsupported("balloon", "the VM has no balloon"));
        }
        let body = ResizeBody {
            desired_ram: None,
            desired_balloon: Some(request.target_mib.saturating_mul(1 << 20)),
        };
        vm.api
            .put(
                endpoint::RESIZE,
                &body,
                &[],
                Instant::now() + self.config.timeouts.control,
            )
            .map(drop)
            .map_err(|error| self.failed_call(vm, "balloon", error))
    }

    // ---- discovery and adoption

    fn discover(&self) -> Result<Discovery> {
        let entries = scan_run_dirs(&self.config.system_dir.join(VMS_DIR), API_SOCKET)
            .map_err(|error| DriverError::io("discover", Disposition::NotApplied, error))?;
        classify(entries, &self.config.owner_key, self.host.view())
    }

    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<ChVm> {
        let mut expect = expect.clone();
        if expect.vmm_uid.is_none() {
            expect.vmm_uid = Some(self.config.account.account(found.manifest.pid)?.uid);
        }
        check_adoption(found, &self.config.owner_key, &expect, self.host.view())?;
        let leaf = self.leaf(found.backend_id);
        let spawned = self
            .host
            .adopt(
                &leaf,
                found.manifest.pid,
                found.manifest.process_start_ticks,
            )
            .map_err(|error| DriverError::AdoptionRefused {
                backend_id: found.backend_id.to_string(),
                reason: format!("the process cannot be bound: {error}"),
                location: snafu::location!(),
            })?;
        let run_dir = self.run_dir(found.backend_id);
        // The sets its journal holds, not given back: a journal that cannot be read is one that
        // cannot be given back, never an empty one.
        let sets = crate::rounds::read_journal(run_dir.path())
            .map_err(|error| DriverError::io("adopt", Disposition::NotApplied, error))?;
        // The VMM answers, and says where its guest stands: a process that holds its claim and
        // not its API, or a VM that is not running or paused, is not adopted.
        let api = ApiClient::new(run_dir.api_socket());
        let refused = |reason: String| DriverError::AdoptionRefused {
            backend_id: found.backend_id.to_string(),
            reason,
            location: snafu::location!(),
        };
        let phase = match api.get::<VmInfo>(
            endpoint::INFO,
            Instant::now() + self.config.timeouts.control,
        ) {
            Ok(info) if info.state == VmState::Running => VmPhase::Running,
            Ok(info) if info.state == VmState::Paused => VmPhase::Suspended,
            Ok(info) => return Err(refused(format!("the VMM reports {:?}", info.state))),
            Err(error) => {
                return Err(refused(format!(
                    "the VMM does not answer `vm.info`: {error}"
                )));
            }
        };
        let spec = found.manifest.spec.spec();
        // The cap is put back to the size the manifest records: a control process that ended
        // between a cap's write and the record of its size left a cap of another size. A cap
        // that cannot be written is logged and the VM is adopted.
        if spec.boot.resizable()
            && let Err(error) = spawned.leaf.write_vcpu_max(spec.size.vcpus())
        {
            tracing::warn!(backend_id = %found.backend_id, %error, vcpus = spec.size.vcpus(), "an adopted VM's vCPU cap was not written");
        }
        self.shares.lock().adopted(
            found.backend_id,
            owed_share(spec.priority, spec.size.vcpus()),
        );
        self.leaves
            .lock()
            .push((found.backend_id, Arc::clone(&spawned.leaf)));
        let taken = Taken {
            backend_id: found.backend_id,
            api,
            run_dir,
            spawned,
            stocked: false,
            own_dirs: Vec::new(),
            kvm_vm: None,
        };
        let vm = Self::handle(taken, found.manifest.clone(), phase, false);
        vm.record.lock().rounds = crate::rounds::MemoryRounds::of_journal(sets);
        // A cut that the dead control process left half made is finished or taken back now; one
        // that nobody can tell of is asked again before the VM's next cut, which it refuses.
        let _ = self.settle_drives(&vm, "adopt");
        Ok(vm)
    }

    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        let found = self.discover()?;
        let mut ended = 0;
        for leftover in &found.pool_leftovers {
            let leaf = self.leaf(leftover.backend_id);
            if let Some(marker) = leftover.marker
                && self.host.view().start_ticks(marker.pid) == Some(marker.start_ticks)
            {
                match self.host.adopt(&leaf, marker.pid, marker.start_ticks) {
                    Ok(spawned) => {
                        let _ = spawned.process.kill();
                        if spawned
                            .process
                            .exit()
                            .wait(self.config.timeouts.kill_exit)
                            .is_none()
                        {
                            tracing::warn!(backend_id = %leftover.backend_id, "a stocked VMM survives its SIGKILL");
                            continue;
                        }
                        self.keeper.retire(leaf.clone(), false);
                    }
                    Err(error) => {
                        tracing::warn!(backend_id = %leftover.backend_id, %error, "a stocked VMM cannot be bound");
                        continue;
                    }
                }
            }
            remove_run_dir(&leftover.run_dir).map_err(|error| {
                DriverError::io("reclaim_pool_leftovers", Disposition::Indeterminate, error)
            })?;
            // A stocked VMM had its own directory in every delta root; no VM was laid out in it.
            let own: Vec<PathBuf> = self
                .config
                .ruleset
                .delta_roots
                .iter()
                .map(|root| own_delta_dir(root, leftover.backend_id))
                .collect();
            remove_own_dirs(&own);
            ended += 1;
        }
        Ok(ended)
    }

    // ---- background work

    fn housekeep(&self, now: Instant) {
        let due = self.shares.lock().take_due(now);
        if !due.is_empty() {
            let leaves = self.leaves.lock();
            for (id, share) in due {
                if let Some((_, leaf)) = leaves.iter().find(|(leaf_id, _)| *leaf_id == id)
                    && let Err(error) = leaf.write_share(share)
                {
                    tracing::warn!(backend_id = %id, %error, "a leaf keeps its start weight");
                }
            }
        }
        // One VMM per pace interval.
        if let Some(pending) = self.advice.next_due(now) {
            let body = MemoryReadAdviceBody {
                advice: Advice::Normal,
            };
            let told = pending.api.put(
                endpoint::MEMORY_READ_ADVICE,
                &body,
                &[],
                Instant::now() + self.config.timeouts.control,
            );
            if let Err(error) = told {
                METRICS.advice_failed();
                tracing::warn!(backend_id = %pending.backend_id, %error, "a VMM keeps random read advice for its life");
            }
        }
    }

    // ---- the stock

    /// Builds one stocked VMM: spawned, its socket answered, its KVM VM made ahead and the
    /// threads every guest has started; its marker written. A failed step ends it.
    pub(crate) fn build_unit(&self) -> Result<Taken> {
        let mut taken = self.spawn(false, None, false)?;
        taken.stocked = true;
        let control = self.config.timeouts.control;
        let result = (|| -> std::result::Result<(), ChError> {
            taken.api.put(
                endpoint::CREATE_VM_AHEAD,
                &CreateVmAheadBody {
                    nested: false,
                    smt: false,
                },
                &[],
                Instant::now() + control,
            )?;
            taken.api.put(
                endpoint::THREADS_AHEAD,
                &ThreadsAhead::every_guest(true, self.config.balloon_free_page_reporting),
                &[],
                Instant::now() + control,
            )?;
            Ok(())
        })();
        if let Err(error) = result {
            return Err(self.abandon(
                taken,
                "the stock's build",
                error.into_driver("the stock's build", Disposition::NotApplied),
            ));
        }
        // The VM made ahead is held, so the VMM's exit does not wait for its end.
        taken.kvm_vm = hold_kvm_vm(&taken);
        let marker = PoolMarker {
            pid: taken.spawned.process.pid(),
            start_ticks: taken.spawned.process.start_ticks(),
            jail: STOCK_SHAPE,
        };
        let written = serde_json::to_vec(&marker)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            .and_then(|bytes| {
                crate::restore::write_atomically(
                    &taken.run_dir.path().join(POOL_MARKER_FILE),
                    &bytes,
                )
            });
        if let Err(error) = written {
            return Err(self.abandon(
                taken,
                "the stock's build",
                DriverError::io("the pool marker", Disposition::NotApplied, error),
            ));
        }
        Ok(taken)
    }

    fn refill_once(&self) -> usize {
        let reservations = self.pool.lock().plan_builds(Instant::now());
        let mut built = 0;
        for reservation in reservations {
            let started = Instant::now();
            let outcome = match self.build_unit() {
                Ok(slot) => {
                    built += 1;
                    agentrun_vmm_driver::pool::BuildOutcome::Built {
                        slot,
                        took: started.elapsed(),
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "a stocked VMM could not be built");
                    agentrun_vmm_driver::pool::BuildOutcome::Failed
                }
            };
            let back = self
                .pool
                .lock()
                .settle(reservation, outcome, Instant::now());
            if let Some(unit) = back {
                self.end_units(vec![unit]);
            }
        }
        let surplus = self.pool.lock().tick(Instant::now());
        self.end_units(surplus);
        built
    }

    fn start_refill(self: &Arc<Self>) -> Result<()> {
        if self.refilling.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        // Recovery's inventory has removed the run directories of gone VMMs: what another
        // start left with none is retired, and the keeper starts before the refill's workers.
        self.retire_leftover_leaves();
        self.keeper.start("ch-leaves").map_err(|error| {
            DriverError::io("start_pool_refill", Disposition::NotApplied, error)
        })?;
        let workers = self.config.pool.refill_concurrency.max(1);
        for worker in 0..workers {
            let inner = Arc::clone(self);
            std::thread::Builder::new()
                .name(format!("ch-refill-{worker}"))
                .spawn(move || {
                    while !inner.stopping.load(Ordering::Acquire) {
                        if worker == 0 {
                            inner.housekeep(Instant::now());
                        }
                        // One reservation a worker: every reservation planned is settled, since
                        // one dropped holds its place for good.
                        let reservation = inner.pool.lock().plan_build(Instant::now());
                        let Some(reservation) = reservation else {
                            if worker == 0 {
                                let surplus = inner.pool.lock().tick(Instant::now());
                                inner.end_units(surplus);
                            }
                            std::thread::sleep(Duration::from_millis(10));
                            continue;
                        };
                        let started = Instant::now();
                        let outcome = match inner.build_unit() {
                            Ok(slot) => agentrun_vmm_driver::pool::BuildOutcome::Built {
                                slot,
                                took: started.elapsed(),
                            },
                            Err(error) => {
                                tracing::warn!(%error, "a stocked VMM could not be built");
                                agentrun_vmm_driver::pool::BuildOutcome::Failed
                            }
                        };
                        let back = inner
                            .pool
                            .lock()
                            .settle(reservation, outcome, Instant::now());
                        if let Some(unit) = back {
                            inner.end_units(vec![unit]);
                        }
                    }
                })
                .map_err(|error| {
                    DriverError::io("start_pool_refill", Disposition::NotApplied, error)
                })?;
        }
        Ok(())
    }
}

/// The backend ID of the next VMM of the start `start`.
fn mint_id(sequence: &AtomicU64, start: u64) -> Result<BackendId> {
    let sequence = sequence.fetch_add(1, Ordering::SeqCst);
    BackendId::new(BackendKind::CloudHypervisor, start, sequence)
        .map_err(|error| DriverError::unsupported("a backend ID", error.to_string()))
}

/// The files of a VM's chain directory: its writable drives' writers, which its VMM opens to
/// read and write, and the other regular files (the sealed deltas under them), which it reads.
pub(crate) fn chain_files(description: &VmDescription) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let writers: Vec<PathBuf> = translate::writable_drives(description)
        .iter()
        .map(|slot| translate::writer_of(description, slot))
        .filter_map(|writer| fs::canonicalize(writer).ok())
        .filter(|writer| fs::metadata(writer).is_ok_and(|meta| meta.is_file()))
        .collect();
    let mut sealed: Vec<PathBuf> = delta_dir_of(description)
        .and_then(|dir| fs::canonicalize(dir).ok())
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| !writers.contains(path))
        .collect();
    sealed.sort();
    (writers, sealed)
}

/// Gives a VM's chain to the VMM of `pid` where this process runs as root: each writer the
/// VMM's account's, each sealed delta readable by every VMM's group (`0640`).
fn give_chain(account: &AccountConfig, description: &VmDescription, pid: u32) -> Result<()> {
    if !rustix::process::geteuid().is_root() {
        return Ok(());
    }
    let refused = |what: &str, path: &Path, error: std::io::Error| {
        DriverError::io(
            "create",
            Disposition::NotApplied,
            std::io::Error::new(error.kind(), format!("{what} {}: {error}", path.display())),
        )
    };
    let id = account.base.saturating_add(pid);
    let (writers, sealed) = chain_files(description);
    for writer in &writers {
        std::os::unix::fs::chown(writer, Some(id), Some(id))
            .map_err(|error| refused("give", writer, error))?;
    }
    // The group reads a sealed file; the owner writes it only where it wrote it before, so a
    // file with no write bit keeps none. A file an earlier restore shared is left as it is.
    for file in &sealed {
        share_file(file, Some(account.group_gid), |path, group| {
            std::os::unix::fs::chown(path, None, Some(group))
        })
        .map_err(|error| refused("share", file, error))?;
    }
    Ok(())
}

/// Makes a VMM's delta directories before its spawn names them: each of its own (`own`) with its
/// parents, mode `0755` (a VM's chain directory is the node's and is there already), and in each
/// its `capture/`, this process's alone.
pub(crate) fn make_delta_dirs(dirs: &[PathBuf], own: bool) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    for dir in dirs {
        if own {
            fs::DirBuilder::new()
                .mode(0o755)
                .recursive(true)
                .create(dir)?;
        }
        capture_dir::make(&dir.join(CAPTURE_DIR))?;
    }
    Ok(())
}

/// Keeps the own directory `kept` of `taken` for its VM, which the node removes with the VM,
/// and removes the others.
fn keep_own_dir(taken: &mut Taken, kept: usize) {
    let others: Vec<PathBuf> = taken
        .own_dirs
        .drain(..)
        .enumerate()
        .filter_map(|(at, dir)| (at != kept).then_some(dir))
        .collect();
    remove_own_dirs(&others);
}

/// Removes a VMM's own delta directories and what a start laid out in them.
pub(crate) fn remove_own_dirs(dirs: &[PathBuf]) {
    for dir in dirs {
        match fs::remove_dir_all(dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(dir = %dir.display(), %error, "a VMM's delta directory was not removed");
            }
        }
    }
}

/// Whether two paths name one directory.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (fs::canonicalize(a), fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// `error` and each of its causes, joined by `: `: a cause flattened into a message keeps the
/// reason its own display leaves to its source.
pub(crate) fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The VM's delta directory, where its root is a local chain: the writer's directory.
pub(crate) fn delta_dir_of(description: &VmDescription) -> Option<PathBuf> {
    translate::writable_drives(description)
        .first()
        .and_then(|slot| {
            translate::writer_of(description, slot)
                .parent()
                .map(Path::to_path_buf)
        })
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
    }
}

impl Driver for CloudHypervisorDriver {
    type Vm = ChVm;

    fn capabilities(&self) -> &CapabilityMatrix {
        &self.inner.matrix
    }

    fn restore_format_key(&self) -> RestoreFormatKey {
        self.inner.format_key.clone()
    }

    fn cpu_templates(&self, catalog: Option<&CpuTemplateCatalog>) -> Result<CpuTemplateSet> {
        let set = match catalog {
            None => derived_set(&self.inner.config.host_cpu_identity),
            Some(catalog) => self.inner.qualify_profiles(catalog)?,
        };
        match self.inner.templates.write() {
            Ok(mut current) => *current = set.clone(),
            Err(poisoned) => *poisoned.into_inner() = set.clone(),
        }
        Ok(set)
    }

    fn probe(&self) -> ProbeReport {
        let config = &self.inner.config;
        ProbeReport {
            lines: vec![
                ProbeLine {
                    feature: "cloud_hypervisor",
                    available: true,
                    detail: format!(
                        "cloud-hypervisor v{} with {} features",
                        config.binary_version.build,
                        config.binary_version.features.len()
                    ),
                },
                ProbeLine {
                    feature: "desktop_devices",
                    available: config.binary_version.desktop(),
                    detail: "the macOS devices".to_string(),
                },
                ProbeLine {
                    feature: "tsc_control",
                    available: config.tsc_control,
                    detail: "a macOS guest needs TSC scaling".to_string(),
                },
            ],
        }
    }

    fn vm_description(&self, vm: &ChVm) -> Option<VmDescription> {
        Some(vm.description())
    }

    fn vm_shape(&self, vm: &ChVm) -> VmShape {
        let description = vm.description();
        VmShape {
            boot: description.spec().boot,
            size: description.spec().size,
        }
    }

    fn exit_fd<'a>(&self, vm: &'a ChVm) -> Option<BorrowedFd<'a>> {
        vm.process.exit_fd()
    }

    fn tap_queues(&self, vm: &ChVm) -> Result<Vec<OwnedFd>> {
        // The queues reached the VMM over its API socket: they are found among its descriptors
        // and copied through its pidfd. A VMM with no pidfd has none to take.
        let Some(pidfd) = vm.process.exit_fd() else {
            return Ok(Vec::new());
        };
        crate::tun_fds::take(vm.process.pid(), pidfd)
            .map_err(|error| DriverError::io("tap_queues", Disposition::NotApplied, error))
    }

    fn vm_usage(&self, vm: &ChVm) -> Option<UsageRead> {
        let leaf = Arc::clone(&vm.leaf);
        Some(UsageRead::new(move || leaf.usage().ok()))
    }

    fn vm_oom_kills(&self, vm: &ChVm) -> Option<u64> {
        vm.leaf.oom_kills().ok()
    }

    fn collect_metrics(&self, out: &mut Vec<MetricSample>) {
        let pool = self.inner.pool.lock();
        let jail = || vec![("jail", STOCK_SHAPE.as_str().to_string())];
        out.push(MetricSample {
            name: "process_pool_available",
            labels: jail(),
            value: pool.ready(STOCK_SHAPE) as f64,
        });
        out.push(MetricSample {
            name: "process_pool_target",
            labels: jail(),
            value: pool.target(STOCK_SHAPE).unwrap_or(0) as f64,
        });
        out.push(MetricSample {
            name: "process_pool_refilling",
            labels: jail(),
            value: pool.building(STOCK_SHAPE) as f64,
        });
    }

    fn create(&self, op: OperationId, request: CreateRequest<'_>) -> Result<ChVm> {
        let result = self.inner.create(request);
        log_outcome("create", op, &result);
        result
    }

    fn read_ahead(&self, image: &Path, runs: &[agentrun_vmm_driver::ByteRun]) {
        let unanswered = self.inner.advice.unanswered();
        self.inner.read_ahead.start(image, runs, unanswered);
    }

    fn restore(&self, op: OperationId, request: RestoreRequest<'_>) -> Result<ChVm> {
        check_restore(
            &request.memory,
            request.mode,
            &self.inner.matrix,
            &self.inner.proofs(),
        )?;
        let result = self.inner.restore(request);
        log_outcome("restore", op, &result);
        result
    }

    fn reconnect_io(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        let deadline = Instant::now() + self.inner.config.timeouts.control;
        vm.api
            .get::<VmmPing>(endpoint::PING, deadline)
            .map(drop)
            .map_err(|error| {
                let disposition = if self.inner.exited(vm) {
                    Disposition::Gone
                } else {
                    Disposition::StillRunning
                };
                error.into_driver("reconnect_io", disposition)
            })
    }

    fn resume_restored(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        self.inner.resume(vm, "resume_restored")?;
        vm.set_phase(VmPhase::Running);
        Ok(())
    }

    fn guest_answered(&self, vm: &ChVm) {
        self.inner.shares.lock().answered(&vm.backend_id);
        let advised = vm.record.lock().advised_random;
        if advised {
            self.inner
                .advice
                .answered(vm.backend_id, vm.api.clone(), Instant::now());
        }
    }

    fn suspend(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        self.inner.pause(vm, "suspend")?;
        vm.set_phase(VmPhase::Suspended);
        Ok(())
    }

    fn unsuspend(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        if vm.phase() == VmPhase::Running {
            // It runs already: a control process that died after the resume asks again, and
            // what follows the resume (a thaw of the guest) is still owed.
            return Ok(());
        }
        self.inner.resume(vm, "unsuspend")?;
        vm.set_phase(VmPhase::Running);
        Ok(())
    }

    fn end(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        vm.signal()
            .map_err(|error| DriverError::io("end", Disposition::Indeterminate, error))
    }

    fn wait_ended(&self, vm: &ChVm, timeout: Duration) -> Option<ExitStatus> {
        vm.process.exit().wait(timeout)
    }

    fn when_ended(&self, vm: &ChVm) -> ExitWatch {
        vm.process.exit()
    }

    fn kill(&self, op: OperationId, vm: ChVm) -> std::result::Result<Ended, HandleBack<ChVm>> {
        let _ = op;
        let watch = vm.process.exit();
        if let Some(status) = watch.status() {
            // A VMM the node's own signal ended is no news.
            if !(vm.signalled() && status == ExitStatus::KILLED) {
                warn_tail(
                    &vm.backend_id.to_string(),
                    "a kill found the VMM exited",
                    &vm.run_dir.vmm_log(),
                );
            }
            self.inner.release(&vm);
            return Ok(Ended {
                status,
                already_exited: true,
            });
        }
        if let Err(error) = vm.signal() {
            return Err(HandleBack::keep(
                vm,
                DriverError::io("kill", Disposition::StillRunning, error),
            ));
        }
        match watch.wait(self.inner.config.timeouts.kill_exit) {
            Some(status) => {
                self.inner.release(&vm);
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

    fn snapshot(&self, op: OperationId, vm: &ChVm, request: CaptureRequest<'_>) -> Result<Capture> {
        let _ = op;
        self.inner.capture(vm, &request, CaptureForm::Resumes)
    }

    fn checkpoint(
        &self,
        op: OperationId,
        vm: ChVm,
        request: CaptureRequest<'_>,
    ) -> std::result::Result<Checkpointed, HandleBack<ChVm>> {
        let _ = op;
        self.inner.checkpoint(vm, &request)
    }

    fn checkpoint_held(
        &self,
        op: OperationId,
        vm: &ChVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        let _ = op;
        self.inner.capture(vm, &request, CaptureForm::Held)
    }

    fn resume_held(&self, op: OperationId, vm: &ChVm, capture: &Capture) -> Result<()> {
        let _ = op;
        self.inner.resume_held(vm, capture)
    }

    fn end_keeping_disks(
        &self,
        op: OperationId,
        vm: ChVm,
    ) -> std::result::Result<Ended, HandleBack<ChVm>> {
        // The run directory holds no disk: the writers stay in their chains.
        self.kill(op, vm)
    }

    fn cut_root(&self, op: OperationId, vm: &ChVm) -> Result<agentrun_vmm_driver::RootCut> {
        let _ = op;
        self.inner.cut_root(vm)
    }

    fn cut_disks(
        &self,
        op: OperationId,
        vm: &ChVm,
        cuts: &[agentrun_vmm_driver::DiskCutRequest],
    ) -> Result<Vec<agentrun_vmm_driver::DiskCut>> {
        let _ = op;
        self.inner.cut_disks(vm, cuts)
    }

    fn index_disks(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        self.inner.index_disks(vm)
    }

    fn checkpoint_manifest_file(&self) -> Option<&'static str> {
        Some(crate::restore::SANDBOX_MANIFEST_FILE)
    }

    fn memory_image(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        Ok(
            crate::manifest::SandboxManifest::read(dir)?.and_then(|manifest| {
                crate::manifest::memory_layout_of(&manifest, dir, MemoryForm::Image)
            }),
        )
    }

    fn memory_layers_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        Ok(
            crate::manifest::SandboxManifest::read(dir)?.and_then(|manifest| {
                crate::manifest::memory_layout_of(&manifest, dir, MemoryForm::Layered)
            }),
        )
    }

    /// The diff of a held capture taken after rounds: only the pages written since their last
    /// set, whole only over their chain.
    fn memory_diff_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        Ok(
            crate::manifest::SandboxManifest::read(dir)?.and_then(|manifest| {
                crate::manifest::memory_layout_of(&manifest, dir, MemoryForm::Diff)
            }),
        )
    }

    fn memory_laid_whole(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = op;
        let Some(mut manifest) = crate::manifest::SandboxManifest::read(dir)? else {
            return Err(DriverError::unsupported(
                "memory_laid_whole",
                "no Cloud Hypervisor checkpoint",
            ));
        };
        if crate::manifest::memory_layout_of(&manifest, dir, MemoryForm::Diff).is_none() {
            return Err(DriverError::unsupported(
                "memory_laid_whole",
                "the checkpoint's memory is no diff in a file of its own",
            ));
        }
        manifest.memory_form = crate::manifest::MemoryFormText::Image;
        manifest
            .write(dir)
            .map_err(|error| DriverError::io("memory_laid_whole", Disposition::NotApplied, error))
    }

    fn describe_snapshot(&self, dir: &Path) -> Result<Option<SnapshotDescription>> {
        Ok(
            crate::manifest::SandboxManifest::read(dir)?.map(|manifest| SnapshotDescription {
                memory_bytes: manifest.spec.memory_bytes(),
                format_key: manifest.format_key,
                description: manifest.spec,
                template: manifest.template,
            }),
        )
    }

    fn validate_snapshot(&self, dir: &Path) -> Result<()> {
        self.inner.validate_snapshot(dir).map(drop)
    }

    fn delete_snapshot(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = op;
        match fs::remove_dir_all(dir) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(DriverError::io(
                "delete_snapshot",
                Disposition::Indeterminate,
                error,
            )),
        }
    }

    fn rebind_snapshot_template(&self, op: OperationId, dir: &Path, template: &str) -> Result<()> {
        let _ = op;
        let Some(mut manifest) = crate::manifest::SandboxManifest::read(dir)? else {
            return Err(DriverError::unsupported(
                "rebind_snapshot_template",
                "no Cloud Hypervisor checkpoint",
            ));
        };
        if template.is_empty() {
            return Err(DriverError::unsupported(
                "rebind_snapshot_template",
                "an empty template",
            ));
        }
        manifest.template = template.to_string();
        manifest.write(dir).map_err(|error| {
            DriverError::io("rebind_snapshot_template", Disposition::NotApplied, error)
        })
    }

    fn attach_fs(
        &self,
        op: OperationId,
        vm: &ChVm,
        fs: &FsAttachment,
        socket: agentrun_vmm_driver::BorrowedEndpoint<'_>,
    ) -> Result<()> {
        let _ = op;
        let Some(path) = socket.path() else {
            return Err(DriverError::unsupported(
                "attach_fs",
                "the daemon's socket has no path",
            ));
        };
        self.inner.attach_fs(vm, fs, path)
    }

    fn detach_fs(&self, op: OperationId, vm: &ChVm, tag: &str) -> Result<()> {
        let _ = op;
        self.inner.detach_fs(vm, tag)
    }

    fn balloon(&self, op: OperationId, vm: &ChVm, request: BalloonRequest) -> Result<()> {
        let _ = op;
        self.inner.balloon(vm, request)
    }

    fn shed(&self, op: OperationId, vm: &ChVm, request: ShedRequest) -> Result<()> {
        let _ = op;
        self.inner.shed(vm, request)
    }

    fn resize(&self, op: OperationId, vm: &ChVm, request: ResizeRequest) -> Result<Resized> {
        let _ = op;
        self.inner.resize(vm, request)
    }

    /// A guest takes rounds where its pages stand on a baseline the dirty log runs from: its
    /// boot's private memory (a zero baseline) or a copy-on-write source. Shared memory, or a
    /// guest restored by a copy, is captured whole and takes none.
    fn takes_rounds(&self, vm: &ChVm) -> bool {
        let record = vm.record.lock();
        !crate::capture::shared_memory(&record.manifest.spec)
            && (crate::capture::booted_cold(&record.manifest)
                || record.manifest.written_pages.is_some())
    }

    fn take_round(&self, op: OperationId, vm: &ChVm, request: RoundRequest<'_>) -> Result<Round> {
        let _ = op;
        self.inner.take_round(vm, &request)
    }

    fn give_back_rounds(&self, op: OperationId, vm: &ChVm) -> Result<()> {
        let _ = op;
        self.inner.give_back_rounds(vm)
    }

    fn discover(&self) -> Result<Discovery> {
        self.inner.discover()
    }

    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<ChVm> {
        self.inner.adopt(found, expect)
    }

    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        self.inner.reclaim_pool_leftovers()
    }

    fn start_pool_refill(&self) -> Result<()> {
        self.inner.start_refill()
    }

    fn begin_hot_work(&self) {
        self.inner.pool.lock().begin_hot_work();
    }

    fn end_hot_work(&self) {
        self.inner.pool.lock().end_hot_work(Instant::now());
    }

    /// A Cloud Hypervisor VMM takes its TAP queues over its API socket at the start, so a take
    /// passes none.
    fn take_process(
        &self,
        op: OperationId,
        shape: JailShape,
        taps: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> Result<Option<BackendId>> {
        let _ = (op, taps, deadline);
        self.inner.take_process(shape)
    }

    fn give_back_process(&self, op: OperationId, backend_id: BackendId) {
        let _ = op;
        self.inner.give_back_process(backend_id);
    }
}

/// Makes the framebuffer file `path` a display device maps: a new regular file of exactly
/// `bytes`, user 0's and `group`'s (where one is given), read and written by both alone, and
/// links it from `run_dir`. A file an earlier attempt of the same VMM left goes first, so the size
/// is always the one asked.
#[cfg(target_os = "linux")]
pub(crate) fn make_framebuffer(
    path: &Path,
    bytes: u64,
    group: Option<u32>,
    run_dir: &RunDir,
) -> Result<()> {
    use rustix::fs::{Gid, Mode, OFlags, Uid};
    let made = (|| -> io::Result<()> {
        remove_if_there(path)?;
        let file = rustix::fs::open(
            path,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )?;
        rustix::fs::ftruncate(&file, bytes)?;
        if let Some(gid) = group {
            rustix::fs::fchown(&file, Some(Uid::ROOT), Some(Gid::from_raw(gid)))?;
        }
        rustix::fs::fchmod(&file, Mode::from_raw_mode(0o660))?;
        let link = run_dir.framebuffer();
        remove_if_there(&link)?;
        std::os::unix::fs::symlink(path, &link)
    })();
    made.map_err(|error| {
        DriverError::io(
            "make the display's framebuffer",
            Disposition::NotApplied,
            io::Error::new(error.kind(), format!("{}: {error}", path.display())),
        )
    })
}

/// A desktop guest's framebuffer is made on Linux alone, where its VMM runs.
#[cfg(not(target_os = "linux"))]
pub(crate) fn make_framebuffer(
    path: &Path,
    bytes: u64,
    group: Option<u32>,
    run_dir: &RunDir,
) -> Result<()> {
    let _ = (path, bytes, group, run_dir);
    Err(DriverError::unsupported(
        "make the display's framebuffer",
        "a desktop guest runs on Linux alone",
    ))
}

#[cfg(target_os = "linux")]
fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn log_outcome<T>(operation: &'static str, op: OperationId, result: &Result<T>) {
    if let Err(error) = result {
        tracing::warn!(operation, op = %op, disposition = %error.disposition(), error = ?error, "a VMM call failed");
    }
}

/// A copy of a stocked VMM's KVM VM descriptor, none where it cannot be taken: its VM then ends
/// in the VMM's exit.
fn hold_kvm_vm(taken: &Taken) -> Option<OwnedFd> {
    let pidfd = taken.spawned.process.exit_fd()?;
    match crate::kvm_vm::take(taken.spawned.process.pid(), pidfd) {
        Ok(copy) => copy,
        Err(error) => {
            tracing::debug!(backend_id = %taken.backend_id, %error, "a stocked VMM's KVM VM is not held");
            None
        }
    }
}

#[cfg(test)]
#[path = "driver.test.rs"]
mod tests;
