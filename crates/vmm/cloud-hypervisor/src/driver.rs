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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, BackendKind, OperationId};
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet, derived_set, qualify};
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, check_adoption, classify, end_nameless,
    remove_run_dir, scan_run_dirs, write_owner_manifest,
};
use agentrun_vmm_driver::jail::account::{AccountConfig, share_file};
use agentrun_vmm_driver::jail::capture_dir::{self, CAPTURE_DIR};
use agentrun_vmm_driver::jail::cgroup::{
    CgroupLeaf, KILLED_LEAF_EMPTY, LeafKeeper, LeafWork, end_left, left_by_others, owed_share,
};
use agentrun_vmm_driver::jail::device_nodes::give_served_devices;
use agentrun_vmm_driver::jail::priority::{Priority, SPAWNED_OOM_SCORE_ADJ, STOCK_OOM_SCORE_ADJ};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR, VSOCK_SOCKET};
use agentrun_vmm_driver::pool::{
    BuildOutcome, HotPace, POOL_MARKER_FILE, PoolMarker, ProcessPool, Take,
};
use agentrun_vmm_driver::pool_metrics::{METRICS as POOL_METRICS, SpawnStep};
use agentrun_vmm_driver::spawn::{SpawnDiagnostics, spawn_wait_error, wait_for_api_socket};
use agentrun_vmm_driver::stock::{Stock, StockKeeper, StockUnit};
use agentrun_vmm_driver::unfinished::{Unfinished, remove_own_dir};
use agentrun_vmm_driver::validate::{check_description, check_restore};
use agentrun_vmm_driver::vmm_log::{VMM_LOG_FILE, warn_tail};
use agentrun_vmm_driver::{
    BalloonRequest, BootLine, Capture, CaptureForm, CaptureRequest, CreateRequest, Driver,
    DriverError, Ended, ExitStatus, ExitWatch, GivenBack, HandleBack, MemoryForm,
    MemoryImageLayout, ProbeLine, ProbeReport, ResizeRequest, Resized, RestoreRequest, Result,
    Round, RoundRequest, ShedRequest, SnapshotDescription, StartRequest, StartStep, StepLaps,
    UsageRead, VmShape,
};
use agentrun_vmm_ir::{
    CapabilityMatrix, FsAttachment, GuestOs, HostPath, JailNetwork, JailShape, MemoryState,
    OwnerManifest, RestoreFormatKey, VmDescription,
};
use parking_lot::Mutex;

use crate::advice::ReadAdvice;
use crate::api::ApiClient;
use crate::api::endpoint;
use crate::api::model::{
    CreateVmAheadBody, FsConfig, PauseSettled, PciDeviceInfo, RemoveDeviceBody, ResizeBody,
    ThreadsAhead, VmInfo, VmState, VmmPing,
};
use crate::config::CloudHypervisorConfig;
use crate::desktop::{DesktopDevices, POINTERS, framebuffer, make_display_dir};
use crate::error::ChError;
use crate::host::{ChHost, SpawnRequest, Spawned};
use crate::spawn::{
    VmmCommand, delta_dirs, descriptor_plan, own_delta_dir, plan_ruleset, staged_api_socket,
    staged_vsock_socket,
};
use crate::translate::{self, Translation};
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
    /// The OOM score it runs at.
    pub(crate) oom_score_adj: i32,
    /// The delta directories its spawn made of its own (`vms/<backend id>` of each delta root),
    /// which go with it until a start claims it and keeps the one its VM is laid out in.
    pub(crate) own_dirs: Vec<PathBuf>,
    /// A copy of the VMM's KVM VM descriptor, taken at a stock's build.
    pub(crate) kvm_vm: Option<OwnedFd>,
    /// How long its spawn waited for its API socket to listen.
    pub(crate) awaited: Duration,
}

impl StockUnit for Taken {
    fn exit(&self) -> ExitWatch {
        self.spawned.process.exit()
    }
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
    /// The ready leaves, the retired ones and the owed CPU shares, kept on a thread of their own
    /// (`ch-leaves`).
    pub(crate) keeper: Arc<LeafKeeper<CgroupLeaf>>,
    pub(crate) advice: ReadAdvice,
    /// The stock's failed builds, told of at 1, 2, 4, 8... in a row and at the end of them.
    failures: agentrun_telemetry::FailureTracker,
    /// The read-ahead of the flat memory images restores map.
    pub(crate) read_ahead: agentrun_vmm_driver::read_ahead::ReadAhead,
    /// The stocked VMMs and the workers that keep them (`ch-refill-<n>`).
    pub(crate) stock: Arc<Stock<Taken>>,
    /// The data runs of the memory files restores map, found once per file.
    pub(crate) data_runs: agentrun_vmm_driver::data_runs::DataRunCache,
    /// Closes the KVM VMs released VMMs held.
    pub(crate) closer: crate::kvm_vm::VmCloser,
    /// The VMMs starts took before laying their disks out, until each start's create or restore
    /// claims its own.
    pub(crate) taken: Mutex<Vec<Taken>>,
    /// What the node's start-up proofs proved: the settings' until they answer.
    pub(crate) proofs: RwLock<agentrun_vmm_ir::HostProofs>,
    /// The restores' loads, told of where one runs late.
    pub(crate) slow: agentrun_vmm_driver::slow_steps::SlowSteps,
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
                .and_then(|key| key.of_guests(config.guest_mark.as_deref()))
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
            let writer = Arc::clone(&host);
            // A ready leaf is named by the backend ID minted when it is made, and is plain.
            let work = LeafWork {
                make: Box::new(move || {
                    let id = mint_id(&sequence, start).map_err(std::io::Error::other)?;
                    let leaf = cgroups.leaf(id);
                    maker.make_leaf(&leaf)?;
                    Ok((id, leaf))
                }),
                remove: Box::new(move |leaf: &CgroupLeaf| remover.remove_leaf(leaf)),
                share: Box::new(move |leaf, share| writer.write_share(leaf, share)),
            };
            LeafKeeper::new(config.ready_leaves, work)
        };
        Ok(CloudHypervisorDriver {
            inner: Arc::new(Inner {
                proofs: RwLock::new(config.proofs),
                slow: agentrun_vmm_driver::slow_steps::SlowSteps::new(),
                advice: ReadAdvice::new(config.burst_restores_at, config.timeouts.control),
                failures: agentrun_telemetry::FailureTracker::new(
                    "the VMM stock's refill",
                    Duration::from_secs(30),
                ),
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
                stock: Stock::new(pool),
                data_runs: agentrun_vmm_driver::data_runs::DataRunCache::new(
                    crate::restore::find_extents,
                ),
                closer: crate::kvm_vm::VmCloser::default(),
                taken: Mutex::new(Vec::new()),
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

    /// The read advice of restore bursts, and the VMMs still to be told to read normally.
    pub fn read_advice(&self) -> &ReadAdvice {
        &self.inner.advice
    }

    /// Stops the background refill, and ends every stocked VMM and every VMM a start took and
    /// has not claimed; the leaf keeper stops after them and removes what it holds.
    ///
    /// The node's copies of their KVM VMs go before the first kill. This process exits next, and
    /// the kernel would close the copies it still holds one after another, each after a wait of
    /// its own; without them the VMMs end their VMs themselves, together, and share one wait.
    pub fn shutdown(&self) {
        let started = Instant::now();
        let mut drained = self.inner.stock.stop();
        drained.append(&mut self.inner.taken.lock());
        for unit in &mut drained {
            unit.kvm_vm = None;
        }
        let ended = drained.len();
        self.inner.end_units(drained);
        if ended > 0 {
            tracing::info!(ended, took = ?started.elapsed(), "ended the process stock");
        }
        self.inner.keeper.stop();
        self.inner.keeper.drain();
        self.inner.advice.normal().stop();
    }

    /// One pass of the leaf keeper on the calling thread: every CPU share due, then at most one
    /// removal of a retired leaf and at most one make.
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
        self.inner.stock.ready(STOCK_SHAPE)
    }

    /// Builds stocked VMMs now, on this thread, up to the pool's deficit; answers how many were
    /// built.
    pub fn refill_once(&self) -> usize {
        self.inner.stock.pass(&*self.inner)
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
    /// rest. A process still in such a leaf is one that nothing can reach any more: it is ended.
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
            // A look that fails keeps the leaf.
            |id| self.run_dir(id).path().try_exists().unwrap_or(true),
        );
        self.keeper
            .retire_left(end_left(left.into_iter().map(|id| self.leaf(id))));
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
        // From here a step that fails takes back all that was made. A ready leaf the spawn never
        // reached goes back to no one: it is retired, as every leaf a failed spawn held.
        let mut unfinished = Unfinished::new(
            &self.keeper,
            run_dir.clone(),
            leaf.clone(),
            own_dirs.clone(),
        );
        // The ruleset grants only what exists at the spawn: the run directory, each delta
        // directory with its `capture/` and a desktop guest's display directory are made first.
        run_dir
            .create(None)
            .and_then(|()| make_delta_dirs(&delta_dirs, chain_dir.is_none()))
            .and_then(|()| match &self.config.ruleset.display_dir {
                Some(root) => make_display_dir(root, &run_dir),
                None => Ok(()),
            })
            .map_err(not_applied)?;
        let ruleset = plan_ruleset(
            &self.config.ruleset,
            &run_dir,
            &delta_dirs,
            self.config.cpu_profile_dir.as_deref(),
        )?;
        let descriptors = descriptor_plan(self.config.max_sandbox_connections)?;
        let command = VmmCommand::new(&self.config.binary, &run_dir)
            .given_back_huge_pages(self.config.given_back_huge_pages);
        let started = Instant::now();
        let request = SpawnRequest {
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
        };
        let spawned = self.host.spawn(&request).map_err(|error| {
            DriverError::retry_after(
                "the VMM's spawn",
                Duration::from_millis(1),
                format!("the VMM could not be spawned: {error}"),
            )
        })?;
        let listens_from = Instant::now();
        let exit = spawned.process.exit();
        unfinished.runs({
            let (process, exit) = (Arc::clone(&spawned.process), exit.clone());
            let bound = self.config.timeouts.kill_exit;
            Box::new(move || {
                let _ = process.kill();
                exit.wait(bound).is_some()
            })
        });
        let socket = staged_api_socket(&run_dir);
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
            return Err(spawn_wait_error(error, &diagnostics));
        }
        let awaited = listens_from.elapsed();
        POOL_METRICS.spawn_step(SpawnStep::Socket, awaited);
        unfinished.finish();
        Ok(Taken {
            backend_id,
            run_dir,
            spawned,
            api: ApiClient::new(socket),
            stocked: false,
            oom_score_adj: SPAWNED_OOM_SCORE_ADJ,
            own_dirs,
            kvm_vm: None,
            awaited,
        })
    }

    /// Takes a VMM for a start before its disks are laid out: a stocked one for a fixed VM
    /// where the stock has one, else one spawned now, either with its own directory in every
    /// delta root, where the start lays its VM out. None where the node names no delta root.
    pub(crate) fn take_process(&self, shape: JailShape) -> Result<Option<BackendId>> {
        if self.config.ruleset.delta_roots.is_empty() {
            return Ok(None);
        }
        let stocked = if shape.resizable {
            Take::Miss
        } else {
            self.stock.take(STOCK_SHAPE)
        };
        let taken = match stocked {
            Take::Slot(taken) => taken,
            Take::Miss => self.spawn(shape.resizable, None, true)?,
        };
        let backend_id = taken.backend_id;
        self.taken.lock().push(taken);
        Ok(Some(backend_id))
    }

    /// Ends a VMM a start took and started no VM in: its directories go. It was given no TAP
    /// queue yet.
    pub(crate) fn give_back_process(&self, backend_id: BackendId) -> GivenBack {
        let taken = {
            let mut taken = self.taken.lock();
            taken
                .iter()
                .position(|unit| unit.backend_id == backend_id)
                .map(|at| taken.swap_remove(at))
        };
        let Some(unit) = taken else {
            return GivenBack::Claimed;
        };
        self.end_units(vec![unit]);
        GivenBack::Ended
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

    /// Ends units together: every end starts before any wait, and one bound holds them all. A
    /// unit's own delta directories go with it, and its held KVM VM goes to a closer thread,
    /// exited or not.
    pub(crate) fn end_units(&self, units: Vec<Taken>) {
        for unit in &units {
            let _ = unit.spawned.process.kill();
        }
        let killed = Instant::now();
        for unit in units {
            let left = self
                .config
                .timeouts
                .kill_exit
                .saturating_sub(killed.elapsed());
            let exited = unit.spawned.process.exit().wait(left).is_some();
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
        // Also where the run directory stays: nobody else knows of the leaf.
        self.keeper.retire(self.leaf(taken.backend_id), !exited);
        let disposition = if !exited {
            Disposition::Indeterminate
        } else if taken.run_dir.remove().is_ok() {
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

    /// A macOS guest's desktop devices; none for any other guest.
    pub(crate) fn desktop_of(
        &self,
        taken: &Taken,
        description: &VmDescription,
    ) -> Option<DesktopDevices> {
        (description.spec().runtime.os == GuestOs::Macos)
            .then(|| self.desktop(&taken.run_dir, taken.backend_id))
            .flatten()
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
            oom_score_adj: SPAWNED_OOM_SCORE_ADJ,
            own_dirs: Vec::new(),
            kvm_vm: vm.kvm_vm.into_inner(),
            awaited: Duration::ZERO,
        }
    }

    /// Makes a macOS guest's framebuffer before its VMM maps it, where the VM's run directory
    /// names it and the node finds the screen; nothing for any other guest. The file goes with
    /// the run directory.
    pub(crate) fn make_framebuffer(
        &self,
        taken: &Taken,
        description: &VmDescription,
    ) -> Result<()> {
        let Some(desktop) = self.desktop_of(taken, description) else {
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
        make_framebuffer(&desktop.framebuffer, desktop.framebuffer_bytes, group)
    }

    fn desktop(&self, run_dir: &RunDir, backend_id: BackendId) -> Option<DesktopDevices> {
        self.config.desktop.as_ref().map(|desktop| DesktopDevices {
            framebuffer: framebuffer(&desktop.display_dir, backend_id),
            framebuffer_bytes: desktop.framebuffer_bytes,
            vmm_dir: run_dir.vmm_dir(),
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
        if let Some(score) = priority.oom_score_write(taken.oom_score_adj) {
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
        // Only now: a taken process has one of the two files at each moment, so a start after a
        // crash finds it. Where both stand, the manifest is the one that counts.
        let _ = fs::remove_file(taken.run_dir.pool_marker());
        self.keeper
            .owe_share(self.leaf(taken.backend_id), priority.share);
        Ok(manifest)
    }

    /// Moves the sockets and the log the VMM made in `vmm/` into the run directory and removes
    /// `vmm/`; the API client follows its socket.
    pub(crate) fn take_sockets(&self, taken: &mut Taken, desktop: bool) -> Result<()> {
        let mut sockets = vec![API_SOCKET, VSOCK_SOCKET];
        if desktop {
            sockets.extend(POINTERS.map(|pointer| pointer.socket));
        }
        let log = taken.run_dir.vmm_dir().join(VMM_LOG_FILE).exists();
        let files: &[&str] = if log { &[VMM_LOG_FILE] } else { &[] };
        taken
            .run_dir
            .take_vmm_files(&sockets, files)
            .map_err(|error| {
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
                unanswered: None,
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

    /// A failed pause: done only if `vm.info` reports Paused; `where_it_runs` where it reports
    /// running; else `gone` or `indeterminate`.
    pub(crate) fn after_failed_pause(
        &self,
        vm: &ChVm,
        operation: &'static str,
        error: ChError,
        where_it_runs: Disposition,
    ) -> Result<()> {
        match self.info(vm) {
            Ok(info) if info.state == VmState::Paused => Ok(()),
            Ok(info) if info.state == VmState::Running => {
                Err(error.into_driver(operation, where_it_runs))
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
            Err(error) => self.after_failed_pause(vm, operation, error, Disposition::StillRunning),
        }
    }

    /// Pauses a running VM whose drives end their requests first, within `settle`. Where one of
    /// them hangs the VMM refuses it: `not_applied`, and the guest never stood still.
    pub(crate) fn pause_settled(
        &self,
        vm: &ChVm,
        operation: &'static str,
        settle: Duration,
    ) -> Result<()> {
        let body = PauseSettled {
            settle_ms: u64::try_from(settle.as_millis()).unwrap_or(u64::MAX),
        };
        let deadline = Instant::now() + settle + self.config.timeouts.pause_resume;
        match vm.api.put(endpoint::PAUSE_SETTLED, &body, &[], deadline) {
            Ok(_) => Ok(()),
            Err(error) => self.after_failed_pause(vm, operation, error, Disposition::NotApplied),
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
        let leaf = self.leaf(backend_id);
        self.keeper.forget_share(&leaf);
        self.advice.normal().forget(backend_id);
        drop(vm.record.lock().unanswered.take());
        if let Err(error) = vm.run_dir.remove() {
            tracing::warn!(backend_id = %backend_id, %error, "a run directory cannot be removed");
        }
        self.keeper.retire(leaf, false);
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
        let entries = scan_run_dirs(&self.config.system_dir.join(VMS_DIR), API_SOCKET, &|id| {
            self.leaf(id).process()
        })
        .map_err(|error| DriverError::io("discover", Disposition::NotApplied, error))?;
        classify(entries, &self.config.owner_key, self.host.view())
    }

    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<ChVm> {
        let mut expect = expect.clone();
        if expect.vmm_uid.is_none() {
            expect.vmm_uid = Some(self.config.account.account(found.manifest.pid)?.uid);
        }
        check_adoption(found, &self.config.owner_key, &expect, self.host.view())?;
        let refused = |reason: String| DriverError::AdoptionRefused {
            backend_id: found.backend_id.to_string(),
            reason,
            location: snafu::location!(),
        };
        let leaf = self.leaf(found.backend_id);
        let spawned = self
            .host
            .adopt(
                &leaf,
                found.manifest.pid,
                found.manifest.process_start_ticks,
            )
            .map_err(|error| {
                // Only a process that is gone is proof: a node short of descriptors asks again.
                if error.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error()) {
                    refused("the process is gone".into())
                } else {
                    DriverError::io("adopt", Disposition::NotApplied, error)
                }
            })?;
        let run_dir = self.run_dir(found.backend_id);
        // The sets its journal holds, not given back: a journal that cannot be read is one that
        // cannot be given back, never an empty one.
        let sets = match crate::rounds::read_journal(run_dir.path()) {
            Err(error) if !expect.to_end => {
                return Err(DriverError::io("adopt", Disposition::NotApplied, error));
            }
            sets => sets.unwrap_or_default(),
        };
        // The VMM says where its guest stands: a VM that is not running or paused is not adopted.
        // One that does not answer has a busy or a stopped API thread, which proves nothing of its
        // guest: it is asked again, and is bound unasked where it is bound to be ended.
        let api = ApiClient::new(run_dir.api_socket());
        let phase = match api.get::<VmInfo>(
            endpoint::INFO,
            Instant::now() + self.config.timeouts.control,
        ) {
            Ok(info) if info.state == VmState::Running => VmPhase::Running,
            Ok(info) if info.state == VmState::Paused => VmPhase::Suspended,
            // Its guest is of no account any more.
            Ok(_) if expect.to_end => VmPhase::Running,
            Ok(info) => return Err(refused(format!("the VMM reports {:?}", info.state))),
            Err(error) if expect.to_end => {
                tracing::warn!(backend_id = %found.backend_id, %error, "a VMM that is to end does not answer `vm.info`");
                VmPhase::Running
            }
            Err(error) => {
                return Err(DriverError::failed(
                    "adopt",
                    Disposition::NotApplied,
                    format!("the VMM does not answer `vm.info`: {error}"),
                ));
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
        self.keeper.adopt_share(
            self.leaf(found.backend_id),
            owed_share(spec.priority, spec.size.vcpus()),
        );
        let taken = Taken {
            backend_id: found.backend_id,
            api,
            run_dir,
            spawned,
            stocked: false,
            oom_score_adj: SPAWNED_OOM_SCORE_ADJ,
            own_dirs: Vec::new(),
            kvm_vm: None,
            awaited: Duration::ZERO,
        };
        let vm = Self::handle(taken, found.manifest.clone(), phase, false);
        vm.record.lock().rounds = crate::rounds::MemoryRounds::of_journal(sets);
        // A cut that the dead control process left half made is finished or taken back now; one
        // that nobody can tell of is asked again before the VM's next cut, which it refuses.
        if !expect.to_end {
            let _ = self.settle_drives(&vm, "adopt");
        }
        Ok(vm)
    }

    fn end_nameless(&self, backend_id: BackendId) -> Result<()> {
        if backend_id.start() == self.config.backend_start {
            return Err(DriverError::unsupported(
                "end_nameless",
                "this start knows its own VMMs",
            ));
        }
        let leaf = self.leaf(backend_id);
        end_nameless(&leaf, self.run_dir(backend_id).path(), KILLED_LEAF_EMPTY)?;
        self.keeper.retire(leaf, false);
        let own: Vec<PathBuf> = self
            .config
            .ruleset
            .delta_roots
            .iter()
            .map(|root| own_delta_dir(root, backend_id))
            .collect();
        remove_own_dirs(&own);
        Ok(())
    }

    /// Every leftover is killed before the first wait, and one bound holds all the waits: VMMs
    /// that end their KVM VMs together share the kernel's wait for it.
    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        let started = Instant::now();
        let found = self.discover()?;
        let mut bound = Vec::with_capacity(found.pool_leftovers.len());
        for leftover in &found.pool_leftovers {
            let leaf = self.leaf(leftover.backend_id);
            let process = match leftover.marker {
                Some(marker)
                    if self.host.view().start_ticks(marker.pid) == Some(marker.start_ticks) =>
                {
                    match self.host.adopt(&leaf, marker.pid, marker.start_ticks) {
                        Ok(spawned) => {
                            let _ = spawned.process.kill();
                            Some(spawned.process)
                        }
                        Err(error) => {
                            tracing::warn!(backend_id = %leftover.backend_id, %error, "a stocked VMM cannot be bound");
                            continue;
                        }
                    }
                }
                _ => None,
            };
            bound.push((leftover, leaf, process));
        }
        let killed = Instant::now();
        let mut ended = 0;
        for (leftover, leaf, process) in bound {
            if let Some(process) = process {
                let left = self
                    .config
                    .timeouts
                    .kill_exit
                    .saturating_sub(killed.elapsed());
                if process.exit().wait(left).is_none() {
                    tracing::warn!(backend_id = %leftover.backend_id, "a stocked VMM survives its SIGKILL");
                    continue;
                }
                self.keeper.retire(leaf, false);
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
        if ended > 0 {
            tracing::info!(ended, took = ?started.elapsed(), "ended what the last process left in stock");
        }
        Ok(ended)
    }

    // ---- the stock

    /// Builds one stocked VMM: spawned, its socket answered, its KVM VM made ahead and the
    /// threads every guest has started; its marker written. A failed step ends it.
    pub(crate) fn build_unit(&self) -> Result<Taken> {
        let mut taken = self.spawn(false, None, false)?;
        taken.stocked = true;
        // One that keeps its first score has its claim write it.
        if (taken.spawned.process)
            .set_oom_score_adj(STOCK_OOM_SCORE_ADJ)
            .is_ok()
        {
            taken.oom_score_adj = STOCK_OOM_SCORE_ADJ;
        }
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

    fn start_refill(self: &Arc<Self>) -> Result<()> {
        // Recovery's inventory has removed the run directories of gone VMMs: what another
        // start left with none is retired, and the keeper starts before the refill's workers.
        self.retire_leftover_leaves();
        self.keeper.start("ch-leaves").map_err(|error| {
            DriverError::io("start_pool_refill", Disposition::NotApplied, error)
        })?;
        self.stock
            .start(
                "ch-refill",
                self.config.pool.refill_concurrency.max(1),
                &Arc::downgrade(self),
            )
            .map_err(|error| DriverError::io("start_pool_refill", Disposition::NotApplied, error))
    }
}

impl StockKeeper<Taken> for Inner {
    fn build(&self, _: JailShape) -> BuildOutcome<Taken> {
        let started = Instant::now();
        match self.build_unit() {
            Ok(slot) => {
                self.failures.success();
                // The wait for the socket grows with the load of the CPUs and says nothing of the
                // kernel's locks, which the pace is for.
                let took = started.elapsed().saturating_sub(slot.awaited);
                BuildOutcome::Built { slot, took }
            }
            Err(error) => {
                self.failures.failure(&error);
                BuildOutcome::Failed
            }
        }
    }

    fn end(&self, units: Vec<Taken>) {
        self.end_units(units);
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
        remove_own_dir(dir);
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
        self.advice.normal().stop();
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

    fn usage_of_all(&self) -> Option<UsageRead> {
        let vms = self.config().cgroups.vms();
        Some(UsageRead::new(move || {
            agentrun_vmm_driver::jail::usage::read_usage(&vms).ok()
        }))
    }

    fn process_stock(&self) -> Option<agentrun_vmm_driver::StockDepth> {
        self.inner.stock.depth()
    }

    fn vm_oom_kills(&self, vm: &ChVm) -> Option<u64> {
        vm.leaf.oom_kills().ok()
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
        let leaf = self.inner.leaf(vm.backend_id);
        self.inner.keeper.guest_answered(&leaf);
        let (advised, unanswered) = {
            let mut record = vm.record.lock();
            (
                std::mem::take(&mut record.advised_random),
                record.unanswered.take(),
            )
        };
        drop(unanswered);
        if advised {
            let (api, exit) = (vm.api.clone(), vm.process.exit());
            (self.inner.advice.normal()).answered(vm.backend_id, api, exit, Instant::now());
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
                    &format!("a kill found that the VMM {status}"),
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
        vm: &ChVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        let _ = op;
        self.inner.capture(vm, &request, CaptureForm::Ends)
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

    fn resume_stopped(&self, op: OperationId, vm: &ChVm, dir: &Path) -> Result<()> {
        let _ = op;
        self.inner.resume_stopped(vm, dir)
    }

    fn checkpoint_disks(&self, op: OperationId, vm: &ChVm, dir: &Path) -> Result<()> {
        let _ = op;
        self.inner.checkpoint_disks(vm, dir)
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

    fn end_nameless(&self, backend_id: BackendId) -> Result<()> {
        self.inner.end_nameless(backend_id)
    }

    fn end_pool(&self) {
        self.shutdown();
    }

    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        self.inner.reclaim_pool_leftovers()
    }

    fn start_pool_refill(&self) -> Result<()> {
        self.inner.start_refill()
    }

    fn begin_hot_work(&self) {
        self.inner.stock.begin_hot_work();
    }

    fn end_hot_work(&self) {
        self.inner.stock.end_hot_work();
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

    fn give_back_process(&self, op: OperationId, backend_id: BackendId) -> GivenBack {
        let _ = op;
        self.inner.give_back_process(backend_id)
    }
}

/// Makes the framebuffer file `path` a display device maps: a new regular file of exactly
/// `bytes`, user 0's and `group`'s (where one is given), read and written by both alone. A file
/// an earlier attempt of the same VMM left goes first, so the size is always the one asked.
#[cfg(target_os = "linux")]
pub(crate) fn make_framebuffer(path: &Path, bytes: u64, group: Option<u32>) -> Result<()> {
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
        Ok(())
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
pub(crate) fn make_framebuffer(path: &Path, bytes: u64, group: Option<u32>) -> Result<()> {
    let _ = (path, bytes, group);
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
