//! The test node: a fake VMM driver whose VMs live in a host outside the engine, a guest link
//! that reads the fake host, a start assembly over the test VM description, an engine built and
//! started over them, the node's interfaces over the engine, and an HTTP client of its router.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_domain::{MemResize, MemResizeMode, SandboxClass, SandboxLimits, Size, VcpusResize};
use agentrun_error::{BoxError, Disposition};
use agentrun_guest_wire::{GuestWireVersion, HelloAck};
use agentrun_identity::{
    BackendId, BackendKind, ExecutionGeneration, InstanceId, NodeId, NodeTag, OperationId,
    SandboxId, SemanticDigest, TenantId, Uuid,
};
use agentrun_launch::Charge;
use agentrun_node_store::{StoreConfig, StoreIdentity};
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet, derived_set};
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, UnownedReason, UnownedVmm,
};
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CapturedDisk, CreateRequest as DriverCreate, Driver,
    DriverError, Ended, ExitSignal, ExitStatus, ExitWatch, HandleBack, ResizeRequest, Resized,
    RestoreRequest, SnapshotDescription, StockDepth, Vm, VmShape,
};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{
    Adoption, CapabilityMatrix, HostPath, MemoryState, OwnerClaim, OwnerKey, OwnerManifest,
    RestoreFormatKey, RestoreMode, VmDescription, VmSpec,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use agentrun_node::subsystems::{
    CancelFlag, GuestAgent, GuestError, GuestHello, GuestTarget, HookOutcome, HookPoint,
    LaidOutRestore, NetworkPlane, NoNetwork, ResolvedTemplate, RestoreMemory, StartAssembly,
    TemplateHooks,
};
use agentrun_node::{
    CreateRequest, Engine, EngineParts, EngineSettings, LifecyclePolicy, NodeIdentity, StartSource,
    load_or_create_owner_key,
};
use agentrun_node_api::{Credentials, NodeApi, NodeApiSettings};
use agentrun_ticket::{KeyId, TicketIssuer};
use axum::Router;
use http::StatusCode;
use http_body_util::BodyExt;
use tower::ServiceExt;

/// The VM of the tests' template under `dir`, whose tools drive holds an SDK daemon the node was
/// tested with.
fn sdk_spec(dir: &str) -> VmSpec {
    let mut spec = linux_spec(dir).unwrap();
    let (version, commit) = agentrun_node::QUALIFIED_DAEMONS[0];
    spec.tools.envd = Some(agentrun_vmm_ir::EnvdRelease {
        version: version.to_owned(),
        commit: commit.to_owned(),
    });
    spec
}

/// The template every test boots.
pub const TEMPLATE: &str = "t0a1b2c3/base:1";
/// The wall clock the tests start at.
pub const START_MS: i64 = 1_800_000_000_000;
/// The fake checkpoint's manifest.
pub const CHECKPOINT_FILE: &str = "fake-checkpoint.json";
/// The fake checkpoint's memory.
pub const MEMORY_FILE: &str = "memory.fake";

/// A fault the fake host injects into the next call of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FakeFault {
    /// A create fails with this disposition; a VMM survives where the disposition says one may.
    CreateFails(Disposition),
    /// A restore fails with this disposition.
    RestoreFails(Disposition),
    /// A capture fails with this disposition.
    CaptureFails(Disposition),
    /// A kill's VMM survives `SIGKILL`.
    KillSurvives,
    /// A resize fails with this disposition.
    ResizeFails(Disposition),
    /// The next started guest never answers.
    GuestSilent,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum ProcState {
    Running,
    Restored,
    Exited,
}

#[derive(Debug)]
struct Proc {
    backend_id: BackendId,
    pid: u32,
    claim: OwnerClaim,
    template: String,
    description: VmDescription,
    state: ProcState,
    silent: bool,
    oom_kills: u64,
    unowned: bool,
    exit: Arc<ExitSignal>,
}

#[derive(Debug, Default)]
struct HostState {
    procs: BTreeMap<BackendId, Proc>,
    faults: Vec<FakeFault>,
    calls: Vec<&'static str>,
    process_stock: Option<StockDepth>,
}

/// The fake host: its VMMs outlive every engine built over it.
#[derive(Clone, Debug, Default)]
pub struct FakeHost {
    state: Arc<Mutex<HostState>>,
    pids: Arc<AtomicU64>,
}

impl FakeHost {
    /// Arms a fault for the next call of its kind.
    pub fn inject(&self, fault: FakeFault) {
        self.state.lock().faults.push(fault);
    }

    fn take(&self, matches: impl Fn(&FakeFault) -> bool) -> Option<FakeFault> {
        let mut state = self.state.lock();
        let index = state.faults.iter().position(matches)?;
        Some(state.faults.remove(index))
    }

    /// Says how many VMM processes stand ready from now on, and of how many.
    pub fn stock_processes(&self, ready: usize, wanted: usize) {
        self.state.lock().process_stock = Some(StockDepth { ready, wanted });
    }

    /// The backend IDs of the VMMs that run.
    pub fn live(&self) -> Vec<BackendId> {
        self.state
            .lock()
            .procs
            .values()
            .filter(|proc| proc.state != ProcState::Exited)
            .map(|proc| proc.backend_id)
            .collect()
    }

    /// The live VMMs whose claim names `sandbox`.
    pub fn live_of(&self, sandbox: SandboxId) -> Vec<(BackendId, u64)> {
        self.state
            .lock()
            .procs
            .values()
            .filter(|proc| proc.state != ProcState::Exited && proc.claim.sandbox_id == sandbox)
            .map(|proc| (proc.backend_id, proc.claim.generation))
            .collect()
    }

    /// The VMM dies on its own; `oom` marks an OOM kill in its leaf.
    pub fn crash(&self, backend: BackendId, oom: bool) {
        let exit = {
            let mut state = self.state.lock();
            let Some(proc) = state.procs.get_mut(&backend) else {
                return;
            };
            if oom {
                proc.oom_kills += 1;
            }
            proc.state = ProcState::Exited;
            Arc::clone(&proc.exit)
        };
        exit.fire(ExitStatus::KILLED);
    }

    /// Makes a VMM's guest silent or answering.
    pub fn set_silent(&self, backend: BackendId, silent: bool) {
        if let Some(proc) = self.state.lock().procs.get_mut(&backend) {
            proc.silent = silent;
        }
    }

    /// Marks a VMM's claim as one the node cannot verify.
    pub fn disown(&self, backend: BackendId) {
        if let Some(proc) = self.state.lock().procs.get_mut(&backend) {
            proc.unowned = true;
        }
    }

    /// The size a VMM runs at.
    pub fn size(&self, backend: BackendId) -> Option<Size> {
        self.state
            .lock()
            .procs
            .get(&backend)
            .map(|proc| proc.description.spec().size)
    }

    /// The driver calls so far.
    pub fn calls(&self) -> Vec<&'static str> {
        self.state.lock().calls.clone()
    }

    fn answers(&self, backend: BackendId) -> bool {
        self.state
            .lock()
            .procs
            .get(&backend)
            .is_some_and(|proc| proc.state == ProcState::Running && !proc.silent)
    }

    fn exit(&self, backend: BackendId) {
        let exit = {
            let mut state = self.state.lock();
            let Some(proc) = state.procs.get_mut(&backend) else {
                return;
            };
            proc.state = ProcState::Exited;
            Arc::clone(&proc.exit)
        };
        exit.fire(ExitStatus::KILLED);
    }
}

/// A fake VM handle.
#[derive(Debug)]
pub struct FakeVm {
    backend_id: BackendId,
    pid: u32,
}

impl Vm for FakeVm {
    fn backend_id(&self) -> BackendId {
        self.backend_id
    }

    fn pid(&self) -> u32 {
        self.pid
    }
}

#[derive(Serialize, Deserialize)]
struct FakeCheckpoint {
    template: String,
    description: VmDescription,
}

/// The fake driver over a host.
#[derive(Debug)]
pub struct FakeDriver {
    host: FakeHost,
    key: OwnerKey,
    system_dir: PathBuf,
    matrix: CapabilityMatrix,
    format_key: RestoreFormatKey,
    templates: CpuTemplateSet,
    start: u64,
    sequence: AtomicU64,
}

fn failed(operation: &'static str, disposition: Disposition) -> DriverError {
    DriverError::failed(operation, disposition, "an injected fault")
}

impl FakeDriver {
    /// A driver over `host` for the node whose system directory is `system_dir`.
    pub fn new(host: FakeHost, key: OwnerKey, system_dir: &Path) -> Self {
        let mut matrix = CapabilityMatrix::simulated();
        matrix.adoption = Adoption::OwnerClaim;
        FakeDriver {
            host,
            key,
            system_dir: system_dir.to_path_buf(),
            matrix,
            format_key: RestoreFormatKey::simulated().unwrap(),
            templates: derived_set(b"fake"),
            start: u64::from_be_bytes(Uuid::now_v7().as_bytes()[8..].try_into().unwrap()),
            sequence: AtomicU64::new(1),
        }
    }

    fn call(&self, name: &'static str) {
        self.host.state.lock().calls.push(name);
    }

    fn spawn(
        &self,
        claim: &OwnerClaim,
        template: &str,
        description: VmDescription,
        state: ProcState,
    ) -> FakeVm {
        let backend_id = BackendId::new(
            BackendKind::Firecracker,
            self.start,
            self.sequence.fetch_add(1, Ordering::SeqCst),
        )
        .unwrap();
        let pid = u32::try_from(self.host.pids.fetch_add(1, Ordering::SeqCst) + 10_000).unwrap();
        let silent = self
            .host
            .take(|fault| *fault == FakeFault::GuestSilent)
            .is_some();
        let (exit, _) = ExitSignal::new();
        self.host.state.lock().procs.insert(
            backend_id,
            Proc {
                backend_id,
                pid,
                claim: claim.clone(),
                template: template.to_owned(),
                description,
                state,
                silent,
                oom_kills: 0,
                unowned: false,
                exit: Arc::new(exit),
            },
        );
        FakeVm { backend_id, pid }
    }

    fn write_checkpoint(&self, vm: &FakeVm, dir: &Path) -> (Capture, VmDescription) {
        let (template, description) = {
            let state = self.host.state.lock();
            let proc = &state.procs[&vm.backend_id];
            (proc.template.clone(), proc.description.clone())
        };
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(MEMORY_FILE), b"memory").unwrap();
        let bytes = serde_json::to_vec(&FakeCheckpoint {
            template,
            description: description.clone(),
        })
        .unwrap();
        fs::write(dir.join(CHECKPOINT_FILE), bytes).unwrap();
        let capture = Capture {
            form: CaptureForm::Ends,
            dir: dir.to_path_buf(),
            files: Vec::new(),
            memory: agentrun_vmm_driver::MemoryForm::Image,
            memory_bytes: description.memory_bytes(),
            disks: vec![CapturedDisk {
                drive: 0,
                fate: agentrun_vmm_driver::DiskFate::SealedInPlace,
            }],
            description: description.clone(),
            given_back: Vec::new(),
            drops_scratch: false,
        };
        (capture, description)
    }

    fn read_checkpoint(dir: &Path) -> Option<FakeCheckpoint> {
        serde_json::from_slice(&fs::read(dir.join(CHECKPOINT_FILE)).ok()?).ok()
    }

    fn live(&self, vm: &FakeVm, operation: &'static str) -> Result<(), DriverError> {
        let running = self
            .host
            .state
            .lock()
            .procs
            .get(&vm.backend_id)
            .is_some_and(|proc| proc.state != ProcState::Exited);
        if running {
            Ok(())
        } else {
            Err(failed(operation, Disposition::Gone))
        }
    }
}

impl Driver for FakeDriver {
    type Vm = FakeVm;

    fn capabilities(&self) -> &CapabilityMatrix {
        &self.matrix
    }

    fn restore_format_key(&self) -> RestoreFormatKey {
        self.format_key.clone()
    }

    fn process_stock(&self) -> Option<StockDepth> {
        self.host.state.lock().process_stock
    }

    fn cpu_templates(
        &self,
        _catalog: Option<&CpuTemplateCatalog>,
    ) -> agentrun_vmm_driver::Result<CpuTemplateSet> {
        Ok(self.templates.clone())
    }

    fn vm_shape(&self, vm: &FakeVm) -> VmShape {
        let state = self.host.state.lock();
        let spec = state.procs[&vm.backend_id].description.spec();
        VmShape {
            boot: spec.boot,
            size: spec.size,
        }
    }

    fn exit_fd<'a>(&self, _vm: &'a FakeVm) -> Option<BorrowedFd<'a>> {
        None
    }

    /// Host counters stand in for a cgroup: they are gone with the VMM's process.
    fn vm_usage(&self, vm: &FakeVm) -> Option<agentrun_vmm_driver::UsageRead> {
        let (host, backend_id) = (self.host.clone(), vm.backend_id);
        Some(agentrun_vmm_driver::UsageRead::new(move || {
            let state = host.state.lock();
            let spec = state.procs.get(&backend_id)?.description.spec();
            Some(agentrun_vmm_driver::VmUsage {
                cpu_usec: 2_500_000,
                memory_bytes: spec.size.mem_mib() << 20,
                memory_peak_bytes: Some(3 << 30),
                io: Some(agentrun_vmm_driver::VmIo {
                    read_bytes: 4_096,
                    write_bytes: 512,
                }),
                shadow_pages: Some(agentrun_vmm_driver::ShadowPages {
                    bytes: 12 << 20,
                    limit_bytes: Some(5 << 30),
                }),
            })
        }))
    }

    fn vm_oom_kills(&self, vm: &FakeVm) -> Option<u64> {
        self.host
            .state
            .lock()
            .procs
            .get(&vm.backend_id)
            .map(|proc| proc.oom_kills)
    }

    fn create(
        &self,
        _op: OperationId,
        request: DriverCreate<'_>,
    ) -> agentrun_vmm_driver::Result<FakeVm> {
        self.call("create");
        if request.start.description.spec().cpu_template != self.templates.pinned {
            return Err(DriverError::unsupported("create", "another CPU template"));
        }
        let vm = self.spawn(
            request.start.owner,
            request.start.template,
            request.start.description.clone(),
            ProcState::Running,
        );
        if let Some(FakeFault::CreateFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CreateFails(_)))
        {
            if matches!(disposition, Disposition::NotApplied | Disposition::Gone) {
                self.host.exit(vm.backend_id);
            }
            return Err(failed("create", disposition));
        }
        Ok(vm)
    }

    fn restore(
        &self,
        _op: OperationId,
        request: RestoreRequest<'_>,
    ) -> agentrun_vmm_driver::Result<FakeVm> {
        self.call("restore");
        let Some(saved) = FakeDriver::read_checkpoint(request.checkpoint) else {
            return Err(DriverError::unsupported("restore", "no checkpoint"));
        };
        let description = request
            .start
            .description
            .with_size(saved.description.spec().size)
            .unwrap();
        let vm = self.spawn(
            request.start.owner,
            request.start.template,
            description,
            ProcState::Restored,
        );
        if let Some(FakeFault::RestoreFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::RestoreFails(_)))
        {
            if matches!(disposition, Disposition::NotApplied | Disposition::Gone) {
                self.host.exit(vm.backend_id);
            }
            return Err(failed("restore", disposition));
        }
        Ok(vm)
    }

    fn reconnect_io(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.live(vm, "reconnect_io")
    }

    fn resume_restored(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.live(vm, "resume_restored")?;
        if let Some(proc) = self.host.state.lock().procs.get_mut(&vm.backend_id) {
            proc.state = ProcState::Running;
        }
        Ok(())
    }

    fn suspend(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.live(vm, "suspend")
    }

    fn unsuspend(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.live(vm, "unsuspend")
    }

    fn end(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        if self
            .host
            .take(|fault| *fault == FakeFault::KillSurvives)
            .is_some()
        {
            return Err(failed("end", Disposition::Indeterminate));
        }
        self.host.exit(vm.backend_id);
        Ok(())
    }

    fn wait_ended(&self, vm: &FakeVm, timeout: Duration) -> Option<ExitStatus> {
        self.when_ended(vm).wait(timeout)
    }

    fn when_ended(&self, vm: &FakeVm) -> ExitWatch {
        let state = self.host.state.lock();
        state.procs[&vm.backend_id].exit.watch()
    }

    fn kill(&self, _op: OperationId, vm: FakeVm) -> std::result::Result<Ended, HandleBack<FakeVm>> {
        self.call("kill");
        let exited = self
            .host
            .state
            .lock()
            .procs
            .get(&vm.backend_id)
            .is_none_or(|proc| proc.state == ProcState::Exited);
        if exited {
            return Ok(Ended {
                status: ExitStatus::KILLED,
                already_exited: true,
            });
        }
        if self
            .host
            .take(|fault| *fault == FakeFault::KillSurvives)
            .is_some()
        {
            return Err(HandleBack::keep(
                vm,
                failed("kill", Disposition::StillRunning),
            ));
        }
        self.host.exit(vm.backend_id);
        Ok(Ended {
            status: ExitStatus::KILLED,
            already_exited: false,
        })
    }

    fn snapshot(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: CaptureRequest<'_>,
    ) -> agentrun_vmm_driver::Result<Capture> {
        self.call("snapshot");
        self.live(vm, "snapshot")?;
        if let Some(FakeFault::CaptureFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CaptureFails(_)))
        {
            match disposition {
                Disposition::Gone => self.host.exit(vm.backend_id),
                Disposition::Applied => {
                    self.write_checkpoint(vm, request.dir);
                }
                _ => {}
            }
            return Err(failed("snapshot", disposition));
        }
        let (mut capture, _) = self.write_checkpoint(vm, request.dir);
        capture.form = CaptureForm::Resumes;
        Ok(capture)
    }

    fn checkpoint(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: CaptureRequest<'_>,
    ) -> agentrun_vmm_driver::Result<Capture> {
        self.call("checkpoint");
        self.live(vm, "checkpoint")?;
        if let Some(FakeFault::CaptureFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CaptureFails(_)))
        {
            match disposition {
                Disposition::Gone => self.host.exit(vm.backend_id),
                Disposition::Applied => {
                    self.write_checkpoint(vm, request.dir);
                }
                _ => {}
            }
            return Err(failed("checkpoint", disposition));
        }
        let (capture, _) = self.write_checkpoint(vm, request.dir);
        Ok(capture)
    }

    fn checkpoint_held(
        &self,
        _op: OperationId,
        _vm: &FakeVm,
        _request: CaptureRequest<'_>,
    ) -> agentrun_vmm_driver::Result<Capture> {
        Err(DriverError::unsupported(
            "checkpoint_held",
            "the fake holds no VM",
        ))
    }

    fn resume_held(
        &self,
        _op: OperationId,
        _vm: &FakeVm,
        _capture: &Capture,
    ) -> agentrun_vmm_driver::Result<()> {
        Err(DriverError::unsupported(
            "resume_held",
            "the fake holds no VM",
        ))
    }

    fn resume_stopped(
        &self,
        _op: OperationId,
        _vm: &FakeVm,
        _dir: &Path,
    ) -> agentrun_vmm_driver::Result<()> {
        Err(DriverError::unsupported(
            "resume_stopped",
            "the fake stops no VM",
        ))
    }

    fn describe_snapshot(
        &self,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<Option<SnapshotDescription>> {
        Ok(
            FakeDriver::read_checkpoint(dir).map(|checkpoint| SnapshotDescription {
                format_key: self.format_key.clone(),
                memory_bytes: checkpoint.description.memory_bytes(),
                description: checkpoint.description,
                template: checkpoint.template,
            }),
        )
    }

    fn validate_snapshot(&self, dir: &Path) -> agentrun_vmm_driver::Result<()> {
        match FakeDriver::read_checkpoint(dir) {
            Some(_) => Ok(()),
            None => Err(DriverError::unsupported(
                "validate_snapshot",
                "no checkpoint",
            )),
        }
    }

    fn delete_snapshot(&self, _op: OperationId, dir: &Path) -> agentrun_vmm_driver::Result<()> {
        let _ = fs::remove_file(dir.join(CHECKPOINT_FILE));
        let _ = fs::remove_file(dir.join(MEMORY_FILE));
        Ok(())
    }

    fn resize(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: ResizeRequest,
    ) -> agentrun_vmm_driver::Result<Resized> {
        self.call("resize");
        self.live(vm, "resize")?;
        if let Some(FakeFault::ResizeFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::ResizeFails(_)))
        {
            return Err(failed("resize", disposition));
        }
        let mut state = self.host.state.lock();
        let proc = state.procs.get_mut(&vm.backend_id).unwrap();
        proc.description = proc
            .description
            .with_size(request.target)
            .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
        Ok(Resized {
            reached: request.target,
        })
    }

    fn discover(&self) -> agentrun_vmm_driver::Result<Discovery> {
        self.call("discover");
        let state = self.host.state.lock();
        let mut found = Discovery::default();
        let netns = HostPath::new("/run/netns/fake").unwrap();
        for proc in state.procs.values() {
            if proc.state == ProcState::Exited {
                continue;
            }
            let run_dir = self
                .system_dir
                .join("vms")
                .join(proc.backend_id.to_string());
            if proc.unowned || proc.claim.verify(&self.key).is_err() {
                found.unowned.push(UnownedVmm {
                    backend_id: proc.backend_id,
                    run_dir,
                    reason: UnownedReason::ClaimDoesNotVerify,
                });
                continue;
            }
            found.owned.push(DiscoveredVm {
                backend_id: proc.backend_id,
                run_dir,
                manifest: OwnerManifest {
                    version: 1,
                    backend_id: proc.backend_id,
                    pid: proc.pid,
                    process_start_ticks: 1,
                    owner_lease: proc.claim.clone(),
                    template: proc.template.clone(),
                    network_adapter_profile_version: 1,
                    io_engine: None,
                    track_dirty_pages: None,
                    written_pages: None,
                    spec: proc.description.clone(),
                    netns_path: netns.clone(),
                    tap_queue_fds: Vec::new(),
                    memory: MemoryState::BOOTED,
                    attached_fs: Vec::new(),
                },
            });
        }
        Ok(found)
    }

    fn adopt(
        &self,
        found: &DiscoveredVm,
        expect: &AdoptionExpectation,
    ) -> agentrun_vmm_driver::Result<FakeVm> {
        self.call("adopt");
        let state = self.host.state.lock();
        let refuse = |reason: &str| DriverError::AdoptionRefused {
            backend_id: found.backend_id.to_string(),
            reason: reason.to_owned(),
            location: snafu::location!(),
        };
        let proc = state
            .procs
            .get(&found.backend_id)
            .filter(|proc| proc.state != ProcState::Exited)
            .ok_or_else(|| refuse("the process is gone"))?;
        if proc.claim.verify(&self.key).is_err()
            || (!expect.to_end
                && !proc
                    .claim
                    .names_run(expect.sandbox_id, expect.tenant, expect.generation))
        {
            return Err(refuse("the claim does not name the run"));
        }
        Ok(FakeVm {
            backend_id: proc.backend_id,
            pid: proc.pid,
        })
    }

    fn reclaim_pool_leftovers(&self) -> agentrun_vmm_driver::Result<usize> {
        Ok(0)
    }
}

/// What the fake guest does with hooks, and what it was asked.
#[derive(Clone, Debug, Default)]
pub struct Script {
    /// Sandboxes whose `before_checkpoint` hook aborts.
    pub abort_before_checkpoint: Vec<SandboxId>,
    /// An abort of `before_checkpoint` asks for a pause of the disks alone at an expiry.
    pub abort_to_disks_alone: bool,
    /// How long each hook runs.
    pub hook_lasts: Duration,
    /// Every hook the guest ran.
    pub hooks: Vec<(SandboxId, HookPoint, String)>,
    /// Every size the guest was asked to online.
    pub sizes: Vec<(SandboxId, u32, u64)>,
    /// Every seed a restore's guest took.
    pub seeds: Vec<(SandboxId, String)>,
    /// What the hello of each start said of a guest's rest.
    pub settings: Vec<(SandboxId, agentrun_node::GuestSettings)>,
    /// Guests that disqualify themselves at their next answer.
    pub disqualify: Vec<SandboxId>,
    /// Guests that do not answer when an environment is delivered.
    pub no_environment: Vec<SandboxId>,
    /// Each guest's environment: its epoch, revision and map.
    pub environments: BTreeMap<SandboxId, (String, u64, BTreeMap<String, String>)>,
    /// Each guest's application generation.
    pub applications: BTreeMap<SandboxId, u64>,
}

/// The fake guest link: a guest answers while its VMM runs and is not silent.
#[derive(Debug, Default)]
pub struct FakeGuest {
    pub host: FakeHost,
    pub script: Mutex<Script>,
}

impl GuestAgent for FakeGuest {
    fn wait_ready(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        _expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError> {
        loop {
            if cancel.is_cancelled() {
                return Err(GuestError::Cancelled);
            }
            if self.script.lock().disqualify.contains(&target.sandbox_id) {
                return Err(GuestError::Disqualified {
                    reason: "another wire major".into(),
                });
            }
            if self.host.answers(target.backend_id) {
                let said = (target.sandbox_id, hello.settings);
                self.script.lock().settings.push(said);
                if let Some(restore) = hello.restore {
                    self.script
                        .lock()
                        .seeds
                        .push((target.sandbox_id, restore.seed.machine_id.clone()));
                }
                return Ok(HelloAck {
                    wire: GuestWireVersion::CURRENT,
                    agent: "fake".into(),
                });
            }
            if Instant::now() >= deadline {
                return Err(GuestError::Unanswered {
                    reason: "the guest is silent".into(),
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn probe(&self, target: &GuestTarget, _bound: Duration) -> Result<(), GuestError> {
        if self.host.answers(target.backend_id) {
            Ok(())
        } else {
            Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            })
        }
    }

    fn run_hook(
        &self,
        target: &GuestTarget,
        point: HookPoint,
        key: &str,
        _bound: Duration,
    ) -> Result<HookOutcome, GuestError> {
        let mut script = self.script.lock();
        script
            .hooks
            .push((target.sandbox_id, point, key.to_owned()));
        let lasts = script.hook_lasts;
        drop(script);
        std::thread::sleep(lasts);
        let script = self.script.lock();
        if point == HookPoint::BeforeCheckpoint
            && script.abort_before_checkpoint.contains(&target.sandbox_id)
        {
            return Ok(HookOutcome::Aborted {
                reason: "the script aborts".into(),
                disks_alone_at_expiry: script.abort_to_disks_alone,
            });
        }
        Ok(HookOutcome::Ran)
    }

    fn prepare_capture(
        &self,
        _target: &GuestTarget,
        _steps: &[agentrun_guest_wire::operations::ReclaimStep],
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        Ok(Vec::new())
    }

    fn reclaim(
        &self,
        _target: &GuestTarget,
        _key: &str,
        request: &agentrun_guest_wire::ReclaimGuestRequest,
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        Ok(request
            .steps
            .iter()
            .map(|step| agentrun_guest_wire::operations::ReclaimStepOutcome {
                step: *step,
                outcome: agentrun_guest_wire::operations::ReclaimResult::Ran,
                elapsed_ms: 0,
                bytes: None,
            })
            .collect())
    }

    fn apply_size(
        &self,
        target: &GuestTarget,
        vcpus: u32,
        plugged_mib: u64,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.script
            .lock()
            .sizes
            .push((target.sandbox_id, vcpus, plugged_mib));
        Ok(())
    }

    fn set_environment(
        &self,
        target: &GuestTarget,
        _key: &str,
        delivery: &agentrun_node::subsystems::EnvironmentDelivery,
        _deadline: Instant,
    ) -> Result<agentrun_node::subsystems::GuestEnvironment, GuestError> {
        use agentrun_node::subsystems::EnvironmentMode;
        let epoch = format!("{:032x}", target.generation.0);
        let mut script = self.script.lock();
        if script.no_environment.contains(&target.sandbox_id) {
            return Err(GuestError::Unanswered {
                reason: "the script takes no environment".into(),
            });
        }
        let held = script
            .environments
            .get(&target.sandbox_id)
            .filter(|held| held.0 == epoch)
            .cloned()
            .unwrap_or((epoch, 0, BTreeMap::new()));
        let (epoch, revision, map) = match delivery.mode {
            EnvironmentMode::Read => held,
            EnvironmentMode::Merge => {
                let mut map = held.2;
                map.extend(delivery.entries.clone());
                (held.0, delivery.revision.unwrap_or(held.1 + 1), map)
            }
            EnvironmentMode::Replace => (
                held.0,
                delivery.revision.unwrap_or(held.1 + 1),
                delivery.entries.clone(),
            ),
        };
        script
            .environments
            .insert(target.sandbox_id, (epoch.clone(), revision, map.clone()));
        Ok(agentrun_node::subsystems::GuestEnvironment {
            epoch,
            revision,
            entries: map,
            reader_gid: delivery.reader_gid,
        })
    }

    fn application(
        &self,
        target: &GuestTarget,
        _bound: Duration,
    ) -> Result<agentrun_node::subsystems::GuestApplication, GuestError> {
        let script = self.script.lock();
        let (epoch, revision) = script
            .environments
            .get(&target.sandbox_id)
            .map_or((format!("{:032x}", target.generation.0), 0), |held| {
                (held.0.clone(), held.1)
            });
        Ok(agentrun_node::subsystems::GuestApplication {
            generation: script
                .applications
                .get(&target.sandbox_id)
                .copied()
                .unwrap_or(1),
            phase: "running".to_owned(),
            environment_epoch: epoch,
            environment_revision: revision,
            failure: None,
            last_output: None,
        })
    }

    fn replace_application(
        &self,
        target: &GuestTarget,
        _key: &str,
        _restart: &agentrun_node::subsystems::ApplicationRestart,
        _deadline: Instant,
    ) -> Result<agentrun_node::subsystems::GuestApplication, GuestError> {
        let mut current = self.application(target, Duration::ZERO)?;
        current.generation += 1;
        current.phase = "ready".to_owned();
        self.script
            .lock()
            .applications
            .insert(target.sandbox_id, current.generation);
        Ok(current)
    }

    fn set_memory_guard(
        &self,
        _target: &GuestTarget,
        _early_kill: bool,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Ok(())
    }
}

/// The fake assembly: the test VM description; a restore maps the fake checkpoint's memory.
#[derive(Debug)]
pub struct FakeAssembly {
    pub dir: PathBuf,
    pub hooks: TemplateHooks,
    pub released: Mutex<Vec<(SandboxId, BackendId)>>,
    /// The templates held beside the test template (registered or pulled), with their base.
    pub held: Mutex<Vec<(ResolvedTemplate, Option<PathBuf>)>>,
}

impl StartAssembly for FakeAssembly {
    fn resolve_template(&self, reference: &str) -> Result<ResolvedTemplate, BoxError> {
        if let Some((held, _)) = self
            .held
            .lock()
            .iter()
            .find(|(template, _)| template.reference == reference)
        {
            return Ok(held.clone());
        }
        if reference != TEMPLATE {
            return Err(BoxError::new(
                SandboxId::parse("no such template").expect_err("not a sandbox ID"),
            ));
        }
        Ok(ResolvedTemplate {
            reference: TEMPLATE.to_owned(),
            identity: Some(serde_json::json!({ "root": "sha256:test" })),
            spec: sdk_spec(&self.dir.display().to_string()),
            disk_mib: 1_024,
            kernel: None,
            boot_args: "console=off".to_owned(),
            hooks: self.hooks,
            agent_wire: 1,
            network_adapter_profile_version: 1,
        })
    }

    fn lay_out_boot(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        _template: &ResolvedTemplate,
        spec: VmSpec,
        _process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        Ok(spec)
    }

    fn lay_out_restore(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        _process: Option<BackendId>,
        _memory: agentrun_node::flat::PlannedMemory<'_>,
    ) -> Result<LaidOutRestore, BoxError> {
        Ok(LaidOutRestore {
            spec: saved.spec().clone(),
            memory: RestoreMemory {
                image: checkpoint.join(MEMORY_FILE),
                lineage: Vec::new(),
            },
            mode: RestoreMode::Mmap,
        })
    }

    fn seal(
        &self,
        _sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<serde_json::Value>, BoxError> {
        // It keeps no chain: the disks lie in the checkpoint as they are.
        let hold = capture.dir.file_name().unwrap_or_default();
        let held = agentrun_node::subsystems::HeldChains {
            hold: hold.to_string_lossy().into_owned(),
            drives: Vec::new(),
            memory: None,
        };
        Ok(Some(serde_json::to_value(held).unwrap()))
    }

    fn release(&self, sandbox: SandboxId, backend_id: BackendId) -> Result<(), BoxError> {
        self.released.lock().push((sandbox, backend_id));
        Ok(())
    }

    fn install_pulled(
        &self,
        template: &ResolvedTemplate,
        disk_base: Option<&Path>,
        _chains: Option<agentrun_node::subsystems::TemplateHead>,
    ) -> Result<(), BoxError> {
        let mut held = self.held.lock();
        held.retain(|(kept, _)| kept.reference != template.reference);
        held.push((template.clone(), disk_base.map(Path::to_path_buf)));
        Ok(())
    }
}

pub const CONTROL: &str = "control-token";
pub const ADMIN: &str = "admin-token";
pub const TENANT_TOKEN: &str = "tenant-token";
pub const OTHER_TOKEN: &str = "other-tenant-token";

/// The tenant of every test sandbox.
pub fn tenant() -> TenantId {
    TenantId::from_value(1_234_567).unwrap()
}

/// Another tenant.
pub fn other_tenant() -> TenantId {
    TenantId::from_value(7_654_321).unwrap()
}

/// The ceiling of a test node.
pub fn ceiling() -> Charge {
    Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 0)
}

/// A node over the fake host, its engine started, and its interfaces.
pub struct TestNode {
    pub dir: tempfile::TempDir,
    pub host: FakeHost,
    pub guest: Arc<FakeGuest>,
    pub assembly: Arc<FakeAssembly>,
    pub api: NodeApi<FakeDriver>,
}

impl TestNode {
    /// A standalone node, started and serving.
    pub fn new() -> TestNode {
        TestNode::build(|_, _| {}, true)
    }

    /// A node tuned by `tune`, started where `start` says.
    pub fn build(
        tune: impl FnOnce(&mut EngineSettings, &mut NodeApiSettings),
        start: bool,
    ) -> TestNode {
        TestNode::hooked(TemplateHooks::default(), tune, start)
    }

    /// As [`TestNode::build`], of a node whose templates declare `hooks`.
    pub fn hooked(
        hooks: TemplateHooks,
        tune: impl FnOnce(&mut EngineSettings, &mut NodeApiSettings),
        start: bool,
    ) -> TestNode {
        TestNode::composed(hooks, Arc::new(NoNetwork), tune, start)
    }

    /// A standalone node with this network, started and serving.
    pub fn networked(network: Arc<dyn NetworkPlane>) -> TestNode {
        TestNode::composed(TemplateHooks::default(), network, |_, _| {}, true)
    }

    fn composed(
        hooks: TemplateHooks,
        network: Arc<dyn NetworkPlane>,
        tune: impl FnOnce(&mut EngineSettings, &mut NodeApiSettings),
        start: bool,
    ) -> TestNode {
        let dir = tempfile::Builder::new().prefix("na").tempdir().unwrap();
        let mut settings =
            EngineSettings::new(dir.path(), dir.path().join("run"), dir.path(), ceiling());
        settings.settle_deadline = Duration::from_millis(300);
        settings.resume_release_wait = Duration::from_millis(50);
        settings.seal_retry_gap = Duration::from_millis(1);
        settings.agent_probe_check_bound = Duration::from_millis(50);
        settings.orphan_age_guard = Duration::ZERO;
        settings.startup_build.settle_wait = Duration::ZERO;
        let mut api_settings = NodeApiSettings {
            version: "0.1.0-test".to_owned(),
            data_plane_address: "https://node1.example:7443".to_owned(),
            capabilities: vec!["virt.hardware".to_owned()],
            cpu_template: "t2".to_owned(),
            beat_interval: Duration::from_millis(200),
            ..NodeApiSettings::default()
        };
        tune(&mut settings, &mut api_settings);
        let host = FakeHost::default();
        let guest = Arc::new(FakeGuest {
            host: host.clone(),
            script: Mutex::new(Script::default()),
        });
        let assembly = Arc::new(FakeAssembly {
            dir: dir.path().to_path_buf(),
            hooks,
            released: Mutex::new(Vec::new()),
            held: Mutex::new(Vec::new()),
        });
        let identity = StoreIdentity {
            instance: InstanceId::from_uuid(Uuid::now_v7()),
            boot_id: "boot-1".to_owned(),
        };
        let store = Engine::<FakeDriver>::open_store(
            StoreConfig::new(dir.path()),
            identity.clone(),
            &settings,
        )
        .unwrap();
        let key = load_or_create_owner_key(dir.path()).unwrap();
        let driver = FakeDriver::new(host.clone(), key.clone(), dir.path());
        let node_identity = NodeIdentity::establish(
            &store,
            NodeId::parse("node1").unwrap(),
            identity.instance,
            key,
        )
        .unwrap();
        let managed = settings.managed;
        let mut parts = EngineParts::new(
            settings,
            store,
            driver,
            node_identity,
            Arc::clone(&guest) as Arc<dyn GuestAgent>,
            Arc::clone(&assembly) as Arc<dyn StartAssembly>,
        );
        parts.policies.clone_from(&api_settings.policies);
        parts.network = network;
        let engine = Engine::new(parts).unwrap();
        if start {
            engine.start().unwrap();
        }
        let credentials = Credentials::new()
            .with_control_token(CONTROL)
            .with_admin_token(ADMIN)
            .with_tenant(tenant(), TENANT_TOKEN)
            .with_tenant(other_tenant(), OTHER_TOKEN);
        let tickets =
            (!managed).then(|| TicketIssuer::new(KeyId::parse("k1").unwrap(), &[7u8; 32]));
        let api = NodeApi::new(engine, api_settings, credentials, tickets).unwrap();
        TestNode {
            dir,
            host,
            guest,
            assembly,
            api,
        }
    }

    /// The engine.
    pub fn engine(&self) -> &Engine<FakeDriver> {
        self.api.engine()
    }

    /// The control listener's router.
    pub fn router(&self) -> Router {
        self.api.control_router(None)
    }

    /// The control listener's router, serving `/metrics` of `registry`.
    pub fn router_with_metrics(&self, registry: &'static agentrun_metrics::Registry) -> Router {
        self.api.control_router(Some(registry))
    }

    /// The node's incarnation.
    pub fn instance(&self) -> InstanceId {
        self.engine().identity().instance()
    }

    /// The node's tag.
    pub fn tag(&self) -> NodeTag {
        self.engine().identity().node_tag()
    }

    /// A create of a boot of the test template, as the engine takes it.
    pub fn boot_request(&self, sandbox: SandboxId) -> CreateRequest {
        CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: None,
            not_after_ms: None,
            budget: Duration::from_secs(5),
            digest: SemanticDigest::of_bytes(sandbox.to_string().as_bytes()),
            source: StartSource::Template {
                reference: TEMPLATE.to_owned(),
            },
            size: None,
            vcpus_resize: None,
            mem_resize: None,
            class: SandboxClass::LatencySensitive,
            limits: SandboxLimits::UNLIMITED,
            lifecycle: LifecyclePolicy::default(),
            labels: BTreeMap::new(),
            metadata: BTreeMap::new(),
            disk_mib: None,
        }
    }

    /// Creates a running sandbox of `tenant` through the engine.
    pub fn create_for(&self, tenant: TenantId) -> SandboxId {
        let sandbox = SandboxId::standalone_create(tenant, self.tag());
        self.engine().create(self.boot_request(sandbox)).unwrap();
        sandbox
    }

    /// Creates a running sandbox of the test tenant through the engine.
    pub fn create(&self) -> SandboxId {
        self.create_for(tenant())
    }

    /// Creates a running resizable sandbox: 1 to 4 vCPUs and 2 to 4 GiB, at 1 vCPU and 2 GiB.
    pub fn create_resizable(&self) -> SandboxId {
        let sandbox = SandboxId::standalone_create(tenant(), self.tag());
        let mut request = self.boot_request(sandbox);
        request.size = Some(Size::new(1, 2_048).unwrap());
        request.vcpus_resize = Some(VcpusResize::new(4).unwrap());
        request.mem_resize = Some(MemResize::new(MemResizeMode::GrowAndShrink, 4_096).unwrap());
        self.engine().create(request).unwrap();
        sandbox
    }
}

/// An HTTP answer.
#[derive(Debug)]
pub struct Answer {
    pub status: StatusCode,
    pub headers: http::HeaderMap,
    pub body: serde_json::Value,
}

impl Answer {
    /// The error code of an error answer.
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }

    /// Whether the answer replays an earlier request.
    pub fn replayed(&self) -> bool {
        self.headers
            .get("idempotency-replayed")
            .is_some_and(|value| value == "true")
    }

    /// The `Retry-After` header in seconds.
    pub fn retry_after(&self) -> Option<u64> {
        self.headers
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok())
    }
}

/// Sends one request to `router`.
pub async fn call(
    router: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<serde_json::Value>,
) -> Answer {
    let mut request = http::Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = match body {
        Some(body) => {
            request = request.header("content-type", "application/json");
            axum::body::Body::from(serde_json::to_vec(&body).unwrap())
        }
        None => axum::body::Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    Answer {
        status,
        headers,
        body,
    }
}

/// A mutation body of a new operation over `body`'s digest.
pub fn mutation(tenant: TenantId) -> serde_json::Value {
    let operation = Uuid::now_v7();
    serde_json::json!({
        "request_id": agentrun_identity::Uuid::now_v7(),
        "operation_id": operation,
        "operation_digest": SemanticDigest::of_bytes(operation.as_bytes()).to_string(),
        "tenant_id": tenant.to_string(),
    })
}
