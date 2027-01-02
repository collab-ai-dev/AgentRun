//! The simulated driver.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, BackendKind, ObjectDigest, OperationId, ProcessEpoch};
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet, derived_set};
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, check_adoption, classify, remove_run_dir,
    scan_run_dirs, write_owner_manifest,
};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR};
use agentrun_vmm_driver::timeouts::KILL_EXIT_BOUND;
use agentrun_vmm_driver::validate::{check_description, check_restore};
use agentrun_vmm_driver::vmm_log::warn_tail;
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CapturedDisk, CreateRequest, CutBase, DiskCut,
    DiskCutRequest, Driver, DriverError, Ended, ExitStatus, ExitWatch, FileIdentity, HandleBack,
    MemoryForm, MemoryImageLayout, MemorySource, ProbeLine, ProbeReport, ResizeRequest, Resized,
    RestoreRequest, Result, RootCut, Round, RoundRequest, ShedRequest, SnapshotDescription,
    StartRequest, UsageRead, Vm, VmShape, VmUsage,
};
use agentrun_vmm_ir::{
    Adoption, CapabilityMatrix, HostPath, HostProofs, MemoryState, OwnerKey, OwnerManifest,
    RestoreFormatKey, VmDescription,
};

use crate::checkpoint::{self, SimCheckpoint};
use crate::fault::{Call, Fault};
use crate::guest::{AgentBehavior, Server, SimulatedGuest};
use crate::host::{Edge, SimHost, SimProcess, VmState};
use crate::rounds;

/// The writer of a guest's next memory layer, in its chain directory.
pub const MEMORY_WRITER: &str = "memory.cow";

/// Seals the writer of each chain drive of `vm` where it is.
fn seal_drives(vm: &SimVm) -> agentrun_chains::Result<()> {
    rounds::chain_drives(&vm.process.description())
        .iter()
        .try_for_each(rounds::seal)
}

/// The chain directory of a VM's writable disks: the directory of the first writable drive's
/// file.
fn chain_dir(description: &VmDescription) -> Option<PathBuf> {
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

/// The owner manifest schema the simulated backend writes.
pub const SIM_OWNER_MANIFEST_VERSION: u32 = 1;

/// The simulated backend's settings.
#[derive(Clone)]
pub struct SimConfig {
    /// The node's system directory: `vms/` and the empty namespace's file go under it.
    pub system_dir: PathBuf,
    /// The node's owner key, which verifies the claims discovery reads.
    pub owner_key: OwnerKey,
    /// The prefix of the backend IDs the backend mints.
    pub backend_kind: BackendKind,
    /// The host CPU identity the derived CPU template is named by.
    pub host_cpu_identity: Vec<u8>,
    /// How long a kill waits for the VMM's exit.
    pub kill_exit_bound: Duration,
    /// Whether the VMs copy their written pages in rounds while they run, as a Firecracker or
    /// Cloud Hypervisor node whose start-up probe proved the harvest does.
    pub rounds: bool,
}

impl SimConfig {
    /// The settings of a node at `system_dir` with its owner key.
    pub fn new(system_dir: impl Into<PathBuf>, owner_key: OwnerKey) -> Self {
        SimConfig {
            system_dir: system_dir.into(),
            owner_key,
            backend_kind: BackendKind::Firecracker,
            host_cpu_identity: b"simulated".to_vec(),
            kill_exit_bound: KILL_EXIT_BOUND,
            rounds: true,
        }
    }
}

impl fmt::Debug for SimConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimConfig")
            .field("system_dir", &self.system_dir)
            .field("backend_kind", &self.backend_kind)
            .finish_non_exhaustive()
    }
}

/// A simulated VM's handle. It cannot be copied.
pub struct SimVm {
    backend_id: BackendId,
    process: Arc<SimProcess>,
}

impl SimVm {
    /// The VM's guest.
    pub fn guest(&self) -> Arc<SimulatedGuest> {
        Arc::clone(&self.process.guest)
    }

    /// The VMM's hybrid vsock socket.
    pub fn vsock_socket(&self) -> PathBuf {
        self.process.run_dir.vsock_socket()
    }

    /// The VM's run directory.
    pub fn run_dir(&self) -> &Path {
        self.process.run_dir.path()
    }

    /// Where the VM stands.
    pub fn state(&self) -> VmState {
        self.process.vm_state()
    }
}

impl Vm for SimVm {
    fn backend_id(&self) -> BackendId {
        self.backend_id
    }

    fn pid(&self) -> u32 {
        self.process.pid
    }
}

impl fmt::Debug for SimVm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimVm")
            .field("backend_id", &self.backend_id)
            .field("pid", &self.process.pid)
            .field("state", &self.process.vm_state())
            .finish()
    }
}

/// The simulated backend: the driver interface with no KVM, no isolation and no guest workload.
/// Each VM owns a real Unix socket compatible with hybrid vsock and speaks the guest wire's
/// handshake; a capture writes small placeholder files; a restore rebuilds state.
///
/// Its VMs live in a [`SimHost`] that outlives the backend, so a new backend over the same host
/// and system directory adopts them as a restarted node would: its matrix states adoption by
/// owner claim.
#[derive(Debug)]
pub struct SimBackend {
    config: SimConfig,
    host: SimHost,
    matrix: CapabilityMatrix,
    format_key: RestoreFormatKey,
    templates: CpuTemplateSet,
    start: u64,
    sequence: AtomicU64,
    netns_path: HostPath,
    netns: FileIdentity,
}

const NETNS_FILE: &str = "netns/ariso-sim";

impl SimBackend {
    /// A backend over a host. It makes `vms/` and the file that stands for the node's empty
    /// namespace under the system directory.
    pub fn new(config: SimConfig, host: SimHost) -> Result<Self> {
        let netns_file = config.system_dir.join(NETNS_FILE);
        let prepare = || -> io::Result<FileIdentity> {
            fs::create_dir_all(config.system_dir.join(VMS_DIR))?;
            if let Some(parent) = netns_file.parent() {
                fs::create_dir_all(parent)?;
            }
            if !netns_file.exists() {
                fs::write(&netns_file, b"")?;
            }
            FileIdentity::of_path(&netns_file)
        };
        let netns = prepare().map_err(|error| {
            DriverError::io("the simulated backend", Disposition::NotApplied, error)
        })?;
        let netns_path = HostPath::from_path(&netns_file).map_err(|error| {
            DriverError::unsupported("the simulated backend", error.to_string())
        })?;
        let format_key = RestoreFormatKey::simulated().map_err(|error| {
            DriverError::unsupported("the simulated backend", error.to_string())
        })?;
        let mut matrix = CapabilityMatrix::simulated();
        matrix.adoption = Adoption::OwnerClaim;
        matrix.dirty_tracking = config.rounds;
        let epoch = ProcessEpoch::new_v7();
        let mut start = [0u8; 8];
        start.copy_from_slice(&epoch.as_bytes()[8..]);
        Ok(SimBackend {
            templates: derived_set(&config.host_cpu_identity),
            config,
            host,
            matrix,
            format_key,
            start: u64::from_be_bytes(start),
            sequence: AtomicU64::new(1),
            netns_path,
            netns,
        })
    }

    /// The host the backend's VMs live in.
    pub fn host(&self) -> &SimHost {
        &self.host
    }

    /// The CPU template every VM of this backend names.
    pub fn cpu_template(&self) -> ObjectDigest {
        self.templates.pinned
    }

    /// The path of the node's empty namespace that the owner manifests name.
    pub fn netns_path(&self) -> &HostPath {
        &self.netns_path
    }

    fn mint(&self) -> Result<BackendId> {
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst);
        BackendId::new(self.config.backend_kind, self.start, sequence)
            .map_err(|error| DriverError::unsupported("a backend ID", error.to_string()))
    }

    fn record(
        &self,
        call: &'static str,
        op: Option<OperationId>,
        vm: Option<BackendId>,
        result: Option<Disposition>,
    ) {
        self.host.reach(call, Edge::Return, vm);
        self.host.record(call, op, vm, result);
    }

    fn outcome<T>(
        &self,
        call: &'static str,
        op: OperationId,
        vm: Option<BackendId>,
        result: Result<T>,
    ) -> Result<T> {
        let failed = result.as_ref().err().map(DriverError::disposition);
        self.record(call, Some(op), vm, failed);
        result
    }

    /// What every start checks before anything exists.
    fn preflight(&self, start: &StartRequest<'_>) -> Result<()> {
        check_description(start.description, &self.matrix, &HostProofs::ALL)?;
        start.network.check(start.description)?;
        self.templates.check(&start.description.spec().cpu_template)
    }

    /// Starts a process for a VM and leaves it in `initial`.
    fn start(
        &self,
        start: &StartRequest<'_>,
        description: VmDescription,
        initial: VmState,
        machine_id: Option<String>,
        memory: MemoryState,
    ) -> Result<SimVm> {
        let fault = self.host.take_fault(Call::Start, None);
        if fault == Some(Fault::SpawnFails) {
            return Err(DriverError::retry_after(
                "the VMM's spawn",
                Duration::from_millis(1),
                "no process slot could be taken",
            ));
        }
        let backend_id = self.mint()?;
        let run_dir = RunDir::new(&self.config.system_dir, backend_id);
        let not_applied =
            |error| DriverError::io("the VMM's spawn", Disposition::NotApplied, error);
        run_dir.create(None).map_err(not_applied)?;
        let behavior = if fault == Some(Fault::AgentNeverHello) {
            AgentBehavior::NeverHello
        } else {
            AgentBehavior::Answers
        };
        let guest = SimulatedGuest::new(behavior, machine_id);
        let workload = self.host.workload().map(|workload| (workload, backend_id));
        let servers = match bind(&run_dir, &guest, workload) {
            Ok(servers) => servers,
            Err(error) => {
                let _ = run_dir.remove();
                return Err(not_applied(error));
            }
        };
        let manifest = |pid, start_ticks| OwnerManifest {
            version: SIM_OWNER_MANIFEST_VERSION,
            backend_id,
            pid,
            process_start_ticks: start_ticks,
            owner_lease: start.owner.clone(),
            template: start.template.to_string(),
            network_adapter_profile_version: start.network_adapter_profile_version,
            io_engine: None,
            track_dirty_pages: None,
            written_pages: None,
            spec: description,
            netns_path: self.netns_path.clone(),
            tap_queue_fds: Vec::new(),
            memory,
            attached_fs: Vec::new(),
        };
        let process = self.host.spawn(
            backend_id,
            run_dir.clone(),
            self.netns,
            guest,
            servers,
            manifest,
        );
        let written = write_owner_manifest(run_dir.path(), &process.state.lock().manifest);
        if let Err(error) = written {
            self.discard(&process, true);
            return Err(error);
        }
        match fault {
            Some(Fault::VmmKilledDuringStart { run_dir_stays }) => {
                self.discard(&process, !run_dir_stays);
                let disposition = if run_dir_stays {
                    Disposition::Gone
                } else {
                    Disposition::NotApplied
                };
                return Err(DriverError::failed(
                    "the VMM's start",
                    disposition,
                    "the VMM was killed during the request",
                ));
            }
            Some(Fault::StartSurvivesKill) => {
                return Err(DriverError::failed(
                    "the VMM's start",
                    Disposition::Indeterminate,
                    "the request failed and the VMM survived its kill",
                ));
            }
            _ => {}
        }
        process.set_state(initial);
        Ok(SimVm {
            backend_id,
            process,
        })
    }

    /// Ends a process a start abandons, reading its log, and removes its run directory where
    /// `remove` says.
    fn discard(&self, process: &SimProcess, remove: bool) {
        process.exit(ExitStatus::KILLED);
        warn_tail(
            &process.backend_id.to_string(),
            "a start the node abandoned",
            &process.run_dir.vmm_log(),
        );
        self.host.reap(process.pid);
        if remove {
            let _ = process.run_dir.remove();
        }
    }

    /// Releases an exited VM: the host forgets it and its run directory goes.
    fn release(&self, process: &SimProcess) {
        self.host.reap(process.pid);
        let _ = process.run_dir.remove();
    }

    fn expect_state(
        &self,
        vm: &SimVm,
        operation: &'static str,
        allowed: &[VmState],
    ) -> Result<VmState> {
        let state = vm.process.vm_state();
        if state == VmState::Exited {
            return Err(DriverError::failed(
                operation,
                Disposition::Gone,
                "the VMM exited",
            ));
        }
        if !allowed.contains(&state) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {state:?}"),
            ));
        }
        Ok(state)
    }

    /// Stops the guest and seals each writable disk where it is; `dir` names the capture it is
    /// for.
    fn stop_disks(&self, vm: &SimVm, dir: &Path) -> Result<()> {
        let operation = "checkpoint_disks";
        let before = self.expect_state(vm, operation, &[VmState::Running, VmState::Suspended])?;
        if let Some(Fault::CaptureFails(disposition)) =
            self.host.take_fault(Call::Capture, Some(vm.backend_id))
        {
            match disposition {
                Disposition::Gone => vm.process.exit(ExitStatus::Signaled(9)),
                Disposition::Applied | Disposition::Indeterminate => {
                    vm.process.set_state(VmState::Held);
                }
                Disposition::NotApplied | Disposition::StillRunning => {}
            }
            return Err(DriverError::failed(
                operation,
                disposition,
                "the stop for the disks failed",
            ));
        }
        vm.process.set_state(VmState::Held);
        if let Err(error) = seal_drives(vm) {
            let failed =
                |disposition| DriverError::failed(operation, disposition, error.to_string());
            if self.move_drives_on(vm, dir, operation).is_err() {
                return Err(failed(Disposition::Indeterminate));
            }
            vm.process.set_state(before);
            return Err(failed(Disposition::StillRunning));
        }
        let mut state = vm.process.state.lock();
        state.captured_before = state.captured;
        Ok(())
    }

    fn capture(
        &self,
        vm: &SimVm,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
    ) -> Result<Capture> {
        let operation = form.operation();
        let before = self.expect_state(vm, operation, &[VmState::Running, VmState::Suspended])?;
        // A held capture taken after rounds is the rest of them, as on Firecracker: a diff of the
        // pages written since the last round, whatever form the node asked, whole only over the
        // rounds' chain.
        let request = &CaptureRequest {
            memory: if form == CaptureForm::Held && vm.process.state.lock().rounds.taken > 0 {
                MemoryForm::Diff
            } else {
                request.memory
            },
            discards: None,
            ..*request
        };
        self.check_memory_form(vm, request, operation)?;
        // Every capture but a handoff's held one gives the journal back first; a held one is
        // the rest of the rounds.
        if form != CaptureForm::Held {
            self.give_back_journal(vm, operation)?;
        } else {
            self.settle(vm);
        }
        let after = match form {
            CaptureForm::Resumes => before,
            CaptureForm::Ends | CaptureForm::Held => VmState::Held,
        };
        let description = vm.process.description();
        let io_failed = |error| DriverError::io(operation, Disposition::StillRunning, error);
        match self.host.take_fault(Call::Capture, Some(vm.backend_id)) {
            Some(Fault::CaptureFails(Disposition::NotApplied)) => {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    "the pause was refused",
                ));
            }
            Some(Fault::CaptureFails(Disposition::StillRunning)) => {
                checkpoint::write_partial(request.dir).map_err(io_failed)?;
                vm.process.set_state(before);
                return Err(DriverError::failed(
                    operation,
                    Disposition::StillRunning,
                    "the snapshot failed after the pause; the VM was resumed",
                ));
            }
            Some(Fault::CaptureFails(Disposition::Gone)) => {
                vm.process.exit(ExitStatus::Signaled(9));
                return Err(DriverError::failed(
                    operation,
                    Disposition::Gone,
                    "the VMM died during the capture",
                ));
            }
            Some(Fault::CaptureFails(Disposition::Indeterminate)) => {
                checkpoint::write_partial(request.dir).map_err(io_failed)?;
                vm.process.set_state(VmState::Held);
                return Err(DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    "the snapshot failed and the resume failed",
                ));
            }
            Some(Fault::CaptureFails(Disposition::Applied)) => {
                self.write_checkpoint(vm, request, &description)
                    .map_err(io_failed)?;
                vm.process.set_state(after);
                return Err(DriverError::failed(
                    operation,
                    Disposition::Applied,
                    "the capture was written and its answer lost",
                ));
            }
            _ => {}
        }
        vm.process.set_state(VmState::Held);
        let files = match self.write_checkpoint(vm, request, &description) {
            Ok(files) => files,
            Err(error) => {
                vm.process.set_state(before);
                return Err(io_failed(error));
            }
        };
        if form != CaptureForm::Resumes
            && let Err(error) = seal_drives(vm)
        {
            let failed =
                |disposition| DriverError::failed(operation, disposition, error.to_string());
            if self.move_drives_on(vm, request.dir, operation).is_err() {
                return Err(failed(Disposition::Indeterminate));
            }
            let _ = checkpoint::delete(request.dir);
            vm.process.set_state(before);
            return Err(failed(Disposition::StillRunning));
        }
        vm.process.set_state(after);
        self.captured(vm, request, form)?;
        let layout = description.layout();
        Ok(Capture {
            form,
            dir: request.dir.to_path_buf(),
            files,
            memory: request.memory,
            memory_bytes: description.memory_bytes(),
            disks: layout
                .drives()
                .iter()
                .filter(|drive| !drive.read_only)
                .map(|drive| CapturedDisk {
                    drive: drive.index,
                    fate: form.disks(),
                })
                .collect(),
            description,
            given_back: Vec::new(),
            drops_scratch: false,
        })
    }

    /// Refuses a capture's memory form where Firecracker refuses it: an image of every page
    /// only at a booted guest's first capture (a backend of Cloud Hypervisor's kind dumps every
    /// page at any capture), a layer only over memory the guest stands on, with the writer of
    /// the layer in its chain directory where the VM keeps one.
    fn check_memory_form(
        &self,
        vm: &SimVm,
        request: &CaptureRequest<'_>,
        operation: &'static str,
    ) -> Result<()> {
        if self.config.backend_kind == BackendKind::CloudHypervisor {
            return Ok(());
        }
        let state = vm.process.state.lock();
        match request.memory {
            MemoryForm::Image => {
                if state.manifest.memory != MemoryState::BOOTED || state.captured {
                    return Err(DriverError::unsupported(
                        operation,
                        "an image holds every page only at a booted guest's first capture; a full dump is refused",
                    ));
                }
            }
            MemoryForm::Diff => {}
            MemoryForm::Layered => {
                match &state.manifest.memory {
                    MemoryState::Layered { .. } | MemoryState::Booted { base: Some(_), .. } => {}
                    _ => {
                        return Err(DriverError::unsupported(
                            operation,
                            "the guest's memory stands on no base a layer can lie over",
                        ));
                    }
                };
                // Where the VM keeps a chain directory, the writer must stand in it.
                let writer = chain_dir(&state.manifest.spec).map(|dir| dir.join(MEMORY_WRITER));
                if writer.is_some_and(|writer| !writer.is_file()) {
                    return Err(DriverError::failed(
                        operation,
                        Disposition::NotApplied,
                        "no memory writer stands for the layer",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Records a capture that stood: a booted guest's image becomes the memory it stands on.
    fn captured(&self, vm: &SimVm, request: &CaptureRequest<'_>, form: CaptureForm) -> Result<()> {
        let first_image = {
            let mut state = vm.process.state.lock();
            state.captured_before = std::mem::replace(&mut state.captured, true);
            request.memory == MemoryForm::Image && state.manifest.memory == MemoryState::BOOTED
        };
        if first_image && form.guest_runs_after() {
            let base = HostPath::from_path(&request.dir.join(checkpoint::MEMORY_FILE)).ok();
            self.update_manifest(vm, |manifest| {
                manifest.memory = MemoryState::Booted { base, top: None };
            })?;
        }
        Ok(())
    }

    fn write_checkpoint(
        &self,
        vm: &SimVm,
        request: &CaptureRequest<'_>,
        description: &VmDescription,
    ) -> io::Result<Vec<agentrun_vmm_driver::CapturedFile>> {
        let template = vm.process.state.lock().manifest.template.clone();
        checkpoint::write(
            request.dir,
            &SimCheckpoint {
                schema_version: checkpoint::CHECKPOINT_SCHEMA,
                format_key: self.format_key.clone(),
                template,
                description: description.clone(),
                machine_id: vm.process.guest.machine_id(),
                memory_bytes: description.memory_bytes(),
                memory_form: Some(checkpoint::SimMemoryForm::of(request.memory)),
            },
        )
    }

    /// The layout of the memory of the checkpoint in `dir` where it holds `form`, as Firecracker
    /// answers from its manifest; none where the directory holds no simulated checkpoint.
    fn memory_layout(
        &self,
        dir: &Path,
        form: checkpoint::SimMemoryForm,
        operation: &'static str,
    ) -> Result<Option<MemoryImageLayout>> {
        match checkpoint::read(dir) {
            Ok(Some(checkpoint)) => Ok(checkpoint::memory_layout(&checkpoint, form)),
            Ok(None) => Ok(None),
            Err(error) => Err(DriverError::io(operation, Disposition::NotApplied, error)),
        }
    }

    fn read_checkpoint(&self, dir: &Path) -> Result<SimCheckpoint> {
        match checkpoint::read(dir) {
            Ok(Some(checkpoint)) => Ok(checkpoint),
            Ok(None) => Err(DriverError::unsupported(
                "a simulated checkpoint",
                format!("{} holds no simulated checkpoint", dir.display()),
            )),
            Err(error) => Err(DriverError::io(
                "a simulated checkpoint",
                Disposition::NotApplied,
                error,
            )),
        }
    }

    fn check_format(&self, checkpoint: &SimCheckpoint) -> Result<()> {
        if self.format_key.reads(&checkpoint.format_key) {
            Ok(())
        } else {
            Err(DriverError::unsupported(
                "a simulated checkpoint",
                "this node does not read the checkpoint's restore format",
            ))
        }
    }

    /// Settles a harvest whose answer never came: the simulated VMM answers the next exchange at
    /// once, so the harvest ended and its set (journaled already) stands.
    fn settle(&self, vm: &SimVm) {
        vm.process.state.lock().rounds.unsettled = false;
    }

    /// Gives back every set of the journal, oldest first, after a settle; the count of rounds
    /// taken starts again. A refusal keeps the journal.
    fn give_back_journal(&self, vm: &SimVm, operation: &'static str) -> Result<()> {
        self.settle(vm);
        if vm.process.state.lock().rounds.journal.is_empty() {
            return Ok(());
        }
        if self.host.take_fault(Call::GiveBack, Some(vm.backend_id)) == Some(Fault::GiveBackFails) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the VMM refused a set given back",
            ));
        }
        let mut state = vm.process.state.lock();
        rounds::give_back(&mut state.rounds.journal)
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        state.rounds.taken = 0;
        Ok(())
    }

    /// Moves each drive that the capture into `dir`, or the node, sealed to a new writer.
    fn move_drives_on(&self, vm: &SimVm, dir: &Path, operation: &'static str) -> Result<()> {
        let hold =
            agentrun_chains::names::hold_of_checkpoint(dir).unwrap_or_else(|| "capture".into());
        for drive in rounds::chain_drives(&vm.process.description()) {
            rounds::move_on(&drive, &hold).map_err(|error| {
                DriverError::failed(operation, Disposition::NotApplied, error.to_string())
            })?;
        }
        Ok(())
    }

    /// Takes the capture into `dir` back and runs the VM: the rounds go back, each drive that the
    /// capture or the node sealed moves to a new writer, and the checkpoint's files go.
    fn take_back(&self, vm: &SimVm, dir: &Path, operation: &'static str) -> Result<()> {
        self.give_back_journal(vm, operation)?;
        self.move_drives_on(vm, dir, operation)?;
        checkpoint::delete(dir)
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        {
            let mut state = vm.process.state.lock();
            state.captured = state.captured_before;
        }
        vm.process.set_state(VmState::Running);
        Ok(())
    }

    /// One round: the set journaled first, then its pages copied into the round's directory.
    fn round(&self, vm: &SimVm, request: &RoundRequest<'_>) -> Result<Round> {
        let operation = "take_round";
        if !self.takes_rounds(vm) {
            return Err(DriverError::unsupported(
                operation,
                "the VM takes no rounds",
            ));
        }
        self.expect_state(vm, operation, &[VmState::Running])?;
        self.settle(vm);
        let fault = self.host.take_fault(Call::Round, Some(vm.backend_id));
        if fault == Some(Fault::RoundFails(Disposition::NotApplied)) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the harvest was refused",
            ));
        }
        let description = vm.process.description();
        let (number, pages) = {
            let state = vm.process.state.lock();
            let number = state.rounds.taken.saturating_add(1);
            let pages =
                self.host
                    .take_round_pages(vm.backend_id)
                    .unwrap_or(if state.rounds.taken == 0 {
                        rounds::first_round_pages(description.memory_bytes())
                    } else {
                        rounds::LATER_ROUND_PAGES
                    });
            (number, pages)
        };
        let journal_number = {
            let state = vm.process.state.lock();
            state
                .rounds
                .journal
                .iter()
                .filter_map(|path| path.file_stem()?.to_str()?.parse::<u32>().ok())
                .max()
                .map_or(1, |n| n.saturating_add(1))
        };
        let journaled = rounds::journal(vm.process.run_dir.path(), journal_number, pages)
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        {
            let mut state = vm.process.state.lock();
            state.rounds.journal.push(journaled.clone());
            state.rounds.taken = number;
        }
        match fault {
            Some(Fault::RoundFails(Disposition::Indeterminate)) => {
                let mut state = vm.process.state.lock();
                state.rounds.unsettled = true;
                state.rounds.failed = true;
                return Err(DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    "the harvest's answer never came",
                ));
            }
            Some(Fault::RoundFails(disposition)) => {
                vm.process.state.lock().rounds.failed = true;
                return Err(DriverError::failed(
                    operation,
                    disposition,
                    "the round's copy failed; its set stays in the journal",
                ));
            }
            _ => {}
        }
        if let Err(error) =
            rounds::write_round(request.dir, &journaled, description.memory_bytes(), pages)
        {
            // The set stays in the journal; the stop captures every page.
            vm.process.state.lock().rounds.failed = true;
            return Err(DriverError::io(operation, Disposition::NotApplied, error));
        }
        Ok(Round { number, pages })
    }

    /// Cuts the root's chain while the guest runs.
    fn cut(&self, op: OperationId, vm: &SimVm) -> Result<RootCut> {
        let operation = "cut_root";
        self.expect_state(vm, operation, &[VmState::Running, VmState::Suspended])?;
        let Some(drive) = rounds::root_drive(&vm.process.description()) else {
            return Err(DriverError::unsupported(
                operation,
                "the root is not a local delta",
            ));
        };
        if self.host.take_fault(Call::Cut, Some(vm.backend_id)) == Some(Fault::CutFails) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the drive update was refused",
            ));
        }
        let name = rounds::root_cut_name(&drive, &op.to_string());
        let (sealed, writer) = rounds::cut(&drive, &name).map_err(|error| {
            DriverError::failed(operation, Disposition::NotApplied, error.to_string())
        })?;
        let path = |path: &Path| {
            HostPath::from_path(path)
                .map_err(|error| DriverError::unsupported(operation, error.to_string()))
        };
        Ok(RootCut {
            drive: drive.index(),
            sealed: path(&sealed)?,
            writer: path(&writer)?,
        })
    }

    /// Cuts the chains of the disks `cuts` while the guest runs, in order, with the real seals
    /// and switches. Every disk is checked before the first is cut.
    fn cut_list(&self, vm: &SimVm, cuts: &[DiskCutRequest]) -> Result<Vec<DiskCut>> {
        let operation = "cut_disks";
        self.expect_state(vm, operation, &[VmState::Running, VmState::Suspended])?;
        let description = vm.process.description();
        let mut drives = Vec::with_capacity(cuts.len());
        for (place, cut) in cuts.iter().enumerate() {
            let drive = description
                .layout()
                .drives()
                .iter()
                .find(|slot| slot.index == cut.drive)
                .and_then(rounds::chain_drive);
            let Some(drive) = drive else {
                return Err(DriverError::unsupported(
                    operation,
                    format!("drive {} is not a local delta", cut.drive),
                ));
            };
            let taken = cuts[..place]
                .iter()
                .any(|earlier| earlier.drive == cut.drive || earlier.sealed == cut.sealed);
            if taken || std::fs::symlink_metadata(drive.vm().file(&cut.sealed)).is_ok() {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the sealed name {} was used before", cut.sealed),
                ));
            }
            drive
                .chain()
                .and_then(|chain| chain.check_room_for_cut())
                .map_err(|error| {
                    DriverError::failed(operation, Disposition::NotApplied, error.to_string())
                })?;
            drives.push(drive);
        }
        if self.host.take_fault(Call::Cut, Some(vm.backend_id)) == Some(Fault::CutFails) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the drive update was refused",
            ));
        }
        // Several disks are of one moment: the vCPUs stop for their cuts and run again
        // whatever the cuts answered, also where the stop itself answered an error.
        if drives.len() < 2 || vm.state() != VmState::Running {
            return self.cut_each(vm, &drives, cuts);
        }
        let id = Some(vm.backend_id);
        self.host.reach("cut_stop", Edge::Entry, id);
        vm.process.set_state(VmState::Suspended);
        let stopped = match self.host.take_fault(Call::CutStop, id) {
            Some(Fault::CutStopFails) => Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the stop of the vCPUs was refused",
            )),
            _ => Ok(()),
        };
        let done = match &stopped {
            Ok(()) => self.cut_each(vm, &drives, cuts),
            Err(_) => Ok(Vec::new()),
        };
        let resumed = agentrun_vmm_driver::resume_after_stop(|| {
            match self.host.take_fault(Call::CutResume, id) {
                Some(Fault::CutResumeFails) => Err(()),
                _ => Ok(()),
            }
        });
        if resumed.is_err() {
            return Err(DriverError::failed(
                operation,
                Disposition::Indeterminate,
                "the vCPUs were not resumed after the cut",
            ));
        }
        vm.process.set_state(VmState::Running);
        self.host.reach("cut_stop", Edge::Return, id);
        stopped?;
        done
    }

    /// Cuts each of `drives`, which were checked, in order.
    fn cut_each(
        &self,
        vm: &SimVm,
        drives: &[agentrun_chains::Drive],
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        let operation = "cut_disks";
        let mut done = Vec::with_capacity(cuts.len());
        for (place, (drive, request)) in drives.iter().zip(cuts).enumerate() {
            if place > 0
                && self.host.take_fault(Call::LaterCut, Some(vm.backend_id))
                    == Some(Fault::LaterCutFails)
            {
                return Err(DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    "the drive update of a later disk was refused",
                ));
            }
            // Where nothing was cut yet a refusal leaves the VM as it was.
            let disposition = if place == 0 {
                Disposition::NotApplied
            } else {
                Disposition::Indeterminate
            };
            let failed = |error: agentrun_chains::ChainError| {
                DriverError::failed(operation, disposition, error.to_string())
            };
            let (sealed, writer) = rounds::cut(drive, &request.sealed).map_err(failed)?;
            let chain = drive.chain().map_err(|error| {
                DriverError::failed(operation, Disposition::Indeterminate, error.to_string())
            })?;
            let path = |path: &Path| {
                HostPath::from_path(path)
                    .map_err(|error| DriverError::unsupported(operation, error.to_string()))
            };
            let base = match chain.base() {
                (agentrun_cow::delta::ParentKind::RawFile, name) => {
                    CutBase::File(path(&drive.vm().file(name))?)
                }
                (_, name) => CutBase::Device(name.to_owned()),
            };
            done.push(DiskCut {
                drive: request.drive,
                sealed: path(&sealed)?,
                writer: path(&writer)?,
                size_bytes: chain.size(),
                base,
                // No process holds the files of a simulated disk open.
                takes_folds: true,
            });
        }
        Ok(done)
    }

    fn update_manifest(&self, vm: &SimVm, change: impl FnOnce(&mut OwnerManifest)) -> Result<()> {
        let manifest = {
            let mut state = vm.process.state.lock();
            change(&mut state.manifest);
            state.manifest.clone()
        };
        write_owner_manifest(vm.process.run_dir.path(), &manifest)
    }
}

fn bind(
    run_dir: &RunDir,
    guest: &Arc<SimulatedGuest>,
    workload: Option<(Arc<dyn crate::guest::GuestWorkload>, BackendId)>,
) -> io::Result<Vec<Server>> {
    let vsock = Server::vsock(&run_dir.vsock_socket(), Arc::clone(guest), workload)?;
    match Server::api(&run_dir.api_socket()) {
        Ok(api) => Ok(vec![vsock, api]),
        Err(error) => {
            vsock.stop();
            Err(error)
        }
    }
}

impl Driver for SimBackend {
    type Vm = SimVm;

    fn capabilities(&self) -> &CapabilityMatrix {
        &self.matrix
    }

    fn restore_format_key(&self) -> RestoreFormatKey {
        self.format_key.clone()
    }

    fn cpu_templates(&self, catalog: Option<&CpuTemplateCatalog>) -> Result<CpuTemplateSet> {
        match catalog {
            Some(_) => Err(DriverError::CpuTemplate {
                reason: "a configured CPU template catalog refuses the simulated backend".into(),
                location: snafu::location!(),
            }),
            None => Ok(self.templates.clone()),
        }
    }

    fn probe(&self) -> ProbeReport {
        ProbeReport {
            lines: vec![ProbeLine {
                feature: "in_process",
                available: true,
                detail: "VMs run in the control process with no KVM and no isolation".into(),
            }],
        }
    }

    fn vm_shape(&self, vm: &SimVm) -> VmShape {
        let description = vm.process.description();
        VmShape {
            boot: description.spec().boot,
            size: description.spec().size,
        }
    }

    fn vm_description(&self, vm: &SimVm) -> Option<VmDescription> {
        Some(vm.process.description())
    }

    fn vm_usage(&self, vm: &SimVm) -> Option<UsageRead> {
        let (process, host) = (Arc::clone(&vm.process), self.host.clone());
        Some(UsageRead::new(move || {
            (!process.exited()).then(|| VmUsage {
                cpu_usec: host.cpu_usec(&process),
                memory_bytes: process.description().memory_bytes(),
                ..VmUsage::default()
            })
        }))
    }

    fn create(&self, op: OperationId, request: CreateRequest<'_>) -> Result<SimVm> {
        self.host.reach("create", Edge::Entry, None);
        let start = &request.start;
        let result = self.preflight(start).and_then(|()| {
            self.start(
                start,
                start.description.clone(),
                VmState::Running,
                None,
                MemoryState::BOOTED,
            )
        });
        let id = result.as_ref().ok().map(|vm| vm.backend_id);
        self.outcome("create", op, id, result)
    }

    fn restore(&self, op: OperationId, request: RestoreRequest<'_>) -> Result<SimVm> {
        self.host.reach("restore", Edge::Entry, None);
        let start = &request.start;
        let result = (|| {
            self.preflight(start)?;
            check_restore(
                &request.memory,
                request.mode,
                &self.matrix,
                &HostProofs::ALL,
            )?;
            let checkpoint = self.read_checkpoint(request.checkpoint)?;
            self.check_format(&checkpoint)?;
            let saved = checkpoint.description.spec();
            let asked = start.description.spec();
            if saved.runtime != asked.runtime || saved.boot != asked.boot {
                return Err(DriverError::unsupported(
                    "restore",
                    "the checkpoint's runtime or boot shape is not the VM's",
                ));
            }
            let description = start
                .description
                .with_size(saved.size)
                .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
            let memory = match request.memory {
                MemorySource::LocalImage { path, .. } => {
                    fs::metadata(path).map_err(|error| {
                        DriverError::io("restore", Disposition::NotApplied, error)
                    })?;
                    MemoryState::Booted {
                        base: HostPath::from_path(path).ok(),
                        top: None,
                    }
                }
                MemorySource::Layers { base, layers, .. } => MemoryState::Layered {
                    base: HostPath::from_path(base)
                        .map_err(|error| DriverError::unsupported("restore", error.to_string()))?,
                    top: layers
                        .first()
                        .and_then(|path| HostPath::from_path(path).ok()),
                    devices: Vec::new(),
                },
                _ => MemoryState::BOOTED,
            };
            self.start(
                start,
                description,
                VmState::Restored,
                checkpoint.machine_id,
                memory,
            )
        })();
        let id = result.as_ref().ok().map(|vm| vm.backend_id);
        self.outcome("restore", op, id, result)
    }

    fn reconnect_io(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        let result = self
            .expect_state(vm, "reconnect_io", &[VmState::Restored])
            .map(drop);
        self.outcome("reconnect_io", op, Some(vm.backend_id), result)
    }

    fn resume_restored(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        let result = self
            .expect_state(vm, "resume_restored", &[VmState::Restored])
            .map(|_| vm.process.set_state(VmState::Running));
        self.outcome("resume_restored", op, Some(vm.backend_id), result)
    }

    fn guest_answered(&self, vm: &SimVm) {
        self.record("guest_answered", None, Some(vm.backend_id), None);
    }

    fn suspend(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        self.host.reach("suspend", Edge::Entry, Some(vm.backend_id));
        let result = self
            .expect_state(vm, "suspend", &[VmState::Running])
            .and_then(
                |_| match self.host.take_fault(Call::Suspend, Some(vm.backend_id)) {
                    Some(Fault::PauseFails {
                        reports_running: true,
                    }) => Err(DriverError::failed(
                        "suspend",
                        Disposition::StillRunning,
                        "the pause failed and the VM reports running",
                    )),
                    Some(Fault::PauseFails {
                        reports_running: false,
                    }) => {
                        vm.process.set_state(VmState::Suspended);
                        Err(DriverError::failed(
                            "suspend",
                            Disposition::Indeterminate,
                            "the pause failed and the VM does not report running",
                        ))
                    }
                    _ => {
                        vm.process.set_state(VmState::Suspended);
                        Ok(())
                    }
                },
            );
        self.outcome("suspend", op, Some(vm.backend_id), result)
    }

    fn unsuspend(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        // A guest that runs already is a success: the caller may ask again after a stop.
        let result = self
            .expect_state(vm, "unsuspend", &[VmState::Suspended, VmState::Running])
            .map(|_| vm.process.set_state(VmState::Running));
        self.outcome("unsuspend", op, Some(vm.backend_id), result)
    }

    fn end(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        self.host.reach("end", Edge::Entry, Some(vm.backend_id));
        if self.host.take_fault(Call::Signal, Some(vm.backend_id)) == Some(Fault::SignalFails) {
            let failed = DriverError::failed(
                "end",
                Disposition::Indeterminate,
                "SIGKILL could not be sent",
            );
            return self.outcome("end", op, Some(vm.backend_id), Err(failed));
        }
        if !vm.process.exited()
            && self.host.take_fault(Call::Kill, Some(vm.backend_id)) != Some(Fault::KillSurvives)
        {
            vm.process.exit(ExitStatus::KILLED);
        }
        self.outcome("end", op, Some(vm.backend_id), Ok(()))
    }

    fn wait_ended(&self, vm: &SimVm, timeout: Duration) -> Option<ExitStatus> {
        vm.process.watch().wait(timeout)
    }

    fn when_ended(&self, vm: &SimVm) -> ExitWatch {
        vm.process.watch()
    }

    fn kill(&self, op: OperationId, vm: SimVm) -> std::result::Result<Ended, HandleBack<SimVm>> {
        let id = vm.backend_id;
        self.host.reach("kill", Edge::Entry, Some(id));
        if let Some(status) = vm.process.watch().status() {
            warn_tail(
                &id.to_string(),
                &format!("a kill found that the VMM {status}"),
                &vm.process.run_dir.vmm_log(),
            );
            self.release(&vm.process);
            self.record("kill", Some(op), Some(id), None);
            return Ok(Ended {
                status,
                already_exited: true,
            });
        }
        if self.host.take_fault(Call::Kill, Some(id)) != Some(Fault::KillSurvives) {
            vm.process.exit(ExitStatus::KILLED);
        }
        match vm.process.watch().wait(self.config.kill_exit_bound) {
            Some(status) => {
                self.release(&vm.process);
                self.record("kill", Some(op), Some(id), None);
                Ok(Ended {
                    status,
                    already_exited: false,
                })
            }
            None => {
                self.record("kill", Some(op), Some(id), Some(Disposition::StillRunning));
                Err(HandleBack::keep(
                    vm,
                    DriverError::failed(
                        "kill",
                        Disposition::StillRunning,
                        "the VMM survived SIGKILL past the exit bound",
                    ),
                ))
            }
        }
    }

    fn snapshot(
        &self,
        op: OperationId,
        vm: &SimVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.host
            .reach("snapshot", Edge::Entry, Some(vm.backend_id));
        let result = self.capture(vm, &request, CaptureForm::Resumes);
        self.outcome("snapshot", op, Some(vm.backend_id), result)
    }

    fn checkpoint(
        &self,
        op: OperationId,
        vm: &SimVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.host
            .reach("checkpoint", Edge::Entry, Some(vm.backend_id));
        let result = self.capture(vm, &request, CaptureForm::Ends);
        self.outcome("checkpoint", op, Some(vm.backend_id), result)
    }

    fn checkpoint_held(
        &self,
        op: OperationId,
        vm: &SimVm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        self.host
            .reach("checkpoint_held", Edge::Entry, Some(vm.backend_id));
        let result = self.capture(vm, &request, CaptureForm::Held);
        self.outcome("checkpoint_held", op, Some(vm.backend_id), result)
    }

    fn resume_held(&self, op: OperationId, vm: &SimVm, capture: &Capture) -> Result<()> {
        self.host
            .reach("resume_held", Edge::Entry, Some(vm.backend_id));
        let result = self
            .expect_state(vm, "resume_held", &[VmState::Held])
            .and_then(|_| {
                if self.host.take_fault(Call::ResumeHeld, Some(vm.backend_id))
                    == Some(Fault::ResumeHeldFails)
                {
                    return Err(DriverError::failed(
                        "resume_held",
                        Disposition::NotApplied,
                        "the VM cannot take its pages back",
                    ));
                }
                self.take_back(vm, &capture.dir, "resume_held")
            });
        self.outcome("resume_held", op, Some(vm.backend_id), result)
    }

    fn resume_stopped(&self, op: OperationId, vm: &SimVm, dir: &Path) -> Result<()> {
        self.host
            .reach("resume_stopped", Edge::Entry, Some(vm.backend_id));
        let result = self
            .expect_state(
                vm,
                "resume_stopped",
                &[VmState::Held, VmState::Suspended, VmState::Running],
            )
            .and_then(|_| {
                if self.host.take_fault(Call::ResumeHeld, Some(vm.backend_id))
                    == Some(Fault::ResumeHeldFails)
                {
                    return Err(DriverError::failed(
                        "resume_stopped",
                        Disposition::NotApplied,
                        "the VM cannot take its pages back",
                    ));
                }
                // A first capture may have recorded its image as what the memory stands on.
                let own = match &vm.process.state.lock().manifest.memory {
                    MemoryState::Booted {
                        base: Some(base), ..
                    } => base.as_path().parent() == Some(dir),
                    _ => false,
                };
                if own {
                    self.update_manifest(vm, |manifest| manifest.memory = MemoryState::BOOTED)?;
                }
                self.take_back(vm, dir, "resume_stopped")
            });
        self.outcome("resume_stopped", op, Some(vm.backend_id), result)
    }

    fn checkpoint_disks(&self, op: OperationId, vm: &SimVm, dir: &Path) -> Result<()> {
        self.host
            .reach("checkpoint_disks", Edge::Entry, Some(vm.backend_id));
        let result = self.stop_disks(vm, dir);
        self.outcome("checkpoint_disks", op, Some(vm.backend_id), result)
    }

    fn cut_root(&self, op: OperationId, vm: &SimVm) -> Result<RootCut> {
        self.host
            .reach("cut_root", Edge::Entry, Some(vm.backend_id));
        let result = self.cut(op, vm);
        self.outcome("cut_root", op, Some(vm.backend_id), result)
    }

    fn cut_disks(
        &self,
        op: OperationId,
        vm: &SimVm,
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        self.host
            .reach("cut_disks", Edge::Entry, Some(vm.backend_id));
        let result = self.cut_list(vm, cuts);
        self.outcome("cut_disks", op, Some(vm.backend_id), result)
    }

    fn index_disks(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        let result = (|| {
            self.expect_state(vm, "index_disks", &[VmState::Running, VmState::Suspended])?;
            for drive in rounds::chain_drives(&vm.process.description()) {
                agentrun_chains::ensure_parent_index(&drive).map_err(|error| {
                    DriverError::failed("index_disks", Disposition::NotApplied, error.to_string())
                })?;
            }
            Ok(())
        })();
        self.outcome("index_disks", op, Some(vm.backend_id), result)
    }

    fn checkpoint_manifest_file(&self) -> Option<&'static str> {
        Some(crate::checkpoint::CHECKPOINT_FILE)
    }

    fn describe_snapshot(&self, dir: &Path) -> Result<Option<SnapshotDescription>> {
        let described = match checkpoint::read(dir) {
            Ok(Some(checkpoint)) => Ok(Some(SnapshotDescription {
                format_key: checkpoint.format_key,
                description: checkpoint.description,
                template: checkpoint.template,
                memory_bytes: checkpoint.memory_bytes,
            })),
            Ok(None) => Ok(None),
            Err(error) => Err(DriverError::io(
                "describe_snapshot",
                Disposition::NotApplied,
                error,
            )),
        };
        self.host.reach("describe_snapshot", Edge::Return, None);
        described
    }

    fn memory_image(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        self.memory_layout(dir, checkpoint::SimMemoryForm::Image, "memory_image")
    }

    fn memory_layers_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        self.memory_layout(
            dir,
            checkpoint::SimMemoryForm::Layered,
            "memory_layers_layout",
        )
    }

    fn memory_diff_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        self.memory_layout(dir, checkpoint::SimMemoryForm::Diff, "memory_diff_layout")
    }

    fn memory_laid_whole(&self, op: OperationId, dir: &Path) -> Result<()> {
        let result = match checkpoint::lay_whole(dir) {
            Ok(Some(())) => Ok(()),
            Ok(None) => Err(DriverError::unsupported(
                "memory_laid_whole",
                format!("{} holds no simulated checkpoint of a diff", dir.display()),
            )),
            Err(error) => Err(DriverError::io(
                "memory_laid_whole",
                Disposition::Indeterminate,
                error,
            )),
        };
        self.outcome("memory_laid_whole", op, None, result)
    }

    fn validate_snapshot(&self, dir: &Path) -> Result<()> {
        let checkpoint = self.read_checkpoint(dir)?;
        self.check_format(&checkpoint)
    }

    fn rebind_snapshot_template(&self, op: OperationId, dir: &Path, template: &str) -> Result<()> {
        let result = if template.is_empty() {
            Err(DriverError::unsupported(
                "rebind_snapshot_template",
                "an empty template reference",
            ))
        } else {
            match checkpoint::rebind(dir, template) {
                Ok(Some(())) => Ok(()),
                Ok(None) => Err(DriverError::unsupported(
                    "rebind_snapshot_template",
                    format!("{} holds no simulated checkpoint", dir.display()),
                )),
                Err(error) => Err(DriverError::io(
                    "rebind_snapshot_template",
                    Disposition::Indeterminate,
                    error,
                )),
            }
        };
        self.outcome("rebind_snapshot_template", op, None, result)
    }

    fn delete_snapshot(&self, op: OperationId, dir: &Path) -> Result<()> {
        let result = checkpoint::delete(dir)
            .map_err(|error| DriverError::io("delete_snapshot", Disposition::Indeterminate, error));
        self.outcome("delete_snapshot", op, None, result)
    }

    fn resize(&self, op: OperationId, vm: &SimVm, request: ResizeRequest) -> Result<Resized> {
        self.host.reach("resize", Edge::Entry, Some(vm.backend_id));
        let result = (|| {
            self.expect_state(vm, "resize", &[VmState::Running])?;
            let resized = vm
                .process
                .description()
                .with_size(request.target)
                .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
            match self.host.take_fault(Call::Resize, Some(vm.backend_id)) {
                Some(Fault::ResizeFails {
                    after_cap_moved: false,
                }) => {
                    return Err(DriverError::failed(
                        "resize",
                        Disposition::NotApplied,
                        "a cgroup raise was refused before the cap moved",
                    ));
                }
                Some(Fault::ResizeFails {
                    after_cap_moved: true,
                }) => {
                    return Err(DriverError::failed(
                        "resize",
                        Disposition::Indeterminate,
                        "the VMM failed after the cap moved",
                    ));
                }
                _ => {}
            }
            self.update_manifest(vm, |manifest| manifest.spec = resized)?;
            Ok(Resized {
                reached: request.target,
            })
        })();
        self.outcome("resize", op, Some(vm.backend_id), result)
    }

    fn shed(&self, op: OperationId, vm: &SimVm, request: ShedRequest) -> Result<()> {
        self.host.reach("shed", Edge::Entry, Some(vm.backend_id));
        let result = self
            .expect_state(vm, "shed", &[VmState::Running])
            .and_then(|_| {
                match self.host.take_fault(Call::Shed, Some(vm.backend_id)) {
                    Some(Fault::ShedFails(disposition)) => Err(DriverError::failed(
                        "shed",
                        disposition,
                        "the shed of the guest's free pages failed",
                    )),
                    // A guest with no workload frees nothing: the shed ends at once, unless its
                    // deadline already passed.
                    _ if Instant::now() >= request.deadline => Err(DriverError::failed(
                        "shed",
                        Disposition::NotApplied,
                        "the shed's deadline passed",
                    )),
                    _ => Ok(()),
                }
            });
        self.outcome("shed", op, Some(vm.backend_id), result)
    }

    fn takes_rounds(&self, vm: &SimVm) -> bool {
        let state = vm.process.state.lock();
        self.config.rounds
            && state.vm != VmState::Exited
            && !state.rounds.failed
            && !state.rounds.unsettled
    }

    fn take_round(&self, op: OperationId, vm: &SimVm, request: RoundRequest<'_>) -> Result<Round> {
        self.host
            .reach("take_round", Edge::Entry, Some(vm.backend_id));
        let result = self.round(vm, &request);
        self.outcome("take_round", op, Some(vm.backend_id), result)
    }

    fn give_back_rounds(&self, op: OperationId, vm: &SimVm) -> Result<()> {
        self.host
            .reach("give_back_rounds", Edge::Entry, Some(vm.backend_id));
        let result = self
            .expect_state(
                vm,
                "give_back_rounds",
                &[VmState::Running, VmState::Suspended, VmState::Held],
            )
            .and_then(|_| self.give_back_journal(vm, "give_back_rounds"));
        self.outcome("give_back_rounds", op, Some(vm.backend_id), result)
    }

    fn discover(&self) -> Result<Discovery> {
        let entries = scan_run_dirs(&self.config.system_dir.join(VMS_DIR), API_SOCKET, &|id| {
            self.host.in_leaf(id)
        })
        .map_err(|error| DriverError::io("discover", Disposition::NotApplied, error))?;
        let found = match self.host.take_fault(Call::Discover, None) {
            Some(_) => Err(DriverError::failed(
                "discover",
                Disposition::NotApplied,
                "the run directories do not list",
            )),
            None => classify(entries, &self.config.owner_key, &self.host.view()),
        };
        self.record(
            "discover",
            None,
            None,
            found.as_ref().err().map(DriverError::disposition),
        );
        found
    }

    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<SimVm> {
        self.host
            .reach("adopt", Edge::Entry, Some(found.backend_id));
        let result = check_adoption(found, &self.config.owner_key, expect, &self.host.view())
            .and_then(|()| {
                if !expect.to_end
                    && self
                        .host
                        .take_fault(Call::Adopt, Some(found.backend_id))
                        .is_some()
                {
                    return Err(DriverError::failed(
                        "adopt",
                        Disposition::NotApplied,
                        "the VMM does not answer its API",
                    ));
                }
                let process = self
                    .host
                    .process(found.manifest.pid)
                    .filter(|process| process.backend_id == found.backend_id && !process.exited())
                    .ok_or_else(|| DriverError::AdoptionRefused {
                        backend_id: found.backend_id.to_string(),
                        reason: "the process is gone".into(),
                        location: snafu::location!(),
                    })?;
                // The journal is the one on disk: a set a dead control process journaled stays.
                let journal = match rounds::read_journal(process.run_dir.path()) {
                    Err(error) if !expect.to_end => {
                        return Err(DriverError::io("adopt", Disposition::NotApplied, error));
                    }
                    journal => journal.unwrap_or_default(),
                };
                process.state.lock().rounds.journal = journal;
                Ok(SimVm {
                    backend_id: found.backend_id,
                    process,
                })
            });
        self.record(
            "adopt",
            None,
            Some(found.backend_id),
            result.as_ref().err().map(DriverError::disposition),
        );
        result
    }

    fn end_nameless(&self, backend_id: BackendId) -> Result<()> {
        self.host.end_leaf(backend_id);
        let run_dir = self.config.system_dir.join(VMS_DIR);
        let result = remove_run_dir(&run_dir.join(backend_id.to_string()))
            .map_err(|error| DriverError::io("end_nameless", Disposition::NotApplied, error));
        self.record(
            "end_nameless",
            None,
            Some(backend_id),
            result.as_ref().err().map(DriverError::disposition),
        );
        result
    }

    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        let found = self.discover()?;
        for leftover in &found.pool_leftovers {
            remove_run_dir(&leftover.run_dir).map_err(|error| {
                DriverError::io("reclaim_pool_leftovers", Disposition::Indeterminate, error)
            })?;
        }
        Ok(found.pool_leftovers.len())
    }
}
