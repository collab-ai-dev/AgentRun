//! Test doubles at the engine's crate boundaries: a fake VMM driver whose VMs live in a host that
//! outlives each engine (so a restart adopts them by their owner claims), a guest link that reads
//! the fake host, a start assembly over the test VM description, and a node that builds, crashes
//! and restarts an engine over them.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::{BTreeMap, VecDeque};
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
    ArtifactId, BackendId, BackendKind, ContentDigest, ExecutionGeneration, InstanceId, NodeId,
    NodeTag, OperationId, SandboxId, SemanticDigest, TenantId, Uuid,
};
use agentrun_launch::Charge;
use agentrun_node_store::{StoreConfig, StoreIdentity};
use agentrun_publication::{EncodedContent, PublicationOutcome, PublicationStep, StepKind};
use agentrun_vmm_driver::cpu_template::{CpuTemplateCatalog, CpuTemplateSet, derived_set};
use agentrun_vmm_driver::discovery::{
    AdoptionExpectation, DiscoveredVm, Discovery, UnownedReason, UnownedVmm,
};
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CapturedDisk, CreateRequest as DriverCreate, Driver,
    DriverError, Ended, ExitSignal, ExitStatus, ExitWatch, HandleBack, ResizeRequest, Resized,
    RestoreRequest, SnapshotDescription, Vm, VmShape,
};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{
    Adoption, CapabilityMatrix, HostPath, MemoryState, OwnerClaim, OwnerKey, OwnerManifest,
    RestoreFormatKey, RestoreMode, VmDescription, VmSpec,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::subsystems::{
    CancelFlag, GuestAgent, GuestError, GuestHello, GuestTarget, HookOutcome, HookPoint,
    LaidOutRestore, ResolvedTemplate, RestoreMemory, StartAssembly, TemplateHooks,
};
use crate::{
    CreateRequest, Engine, EngineParts, EngineSettings, LifecyclePolicy, ManualClock, Mutation,
    NodeIdentity, StartSource, load_or_create_owner_key,
};

/// A scratch directory on a filesystem that maps a file's extents: on Linux a local assembly reads
/// a payload's written allocation by them.
pub fn extent_dir(prefix: &str) -> tempfile::TempDir {
    let root = agentrun_block_sys::test_support::extent_scratch_root().unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(root)
        .unwrap()
}

/// The VM of the fake node's templates under `dir`: [`linux_spec`] with a tools drive that holds a
/// daemon the node was tested with.
pub fn sdk_spec(dir: &str) -> agentrun_vmm_ir::VmSpec {
    let mut spec = linux_spec(dir).unwrap();
    let (version, commit) = crate::QUALIFIED_DAEMONS[0];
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
    /// A kill's VMM survives `SIGKILL`: the signal does not reach it.
    KillSurvives,
    /// A kill's VMM has its `SIGKILL` and outlives it, held in I/O, until the host ends it.
    KillOutlived,
    /// A resize fails with this disposition.
    ResizeFails(Disposition),
    /// The next started guest never answers.
    GuestSilent,
    /// Every checkpoint holds its memory whole as one image (a flag, never taken).
    WholeMemory,
    /// The next detach of a filesystem device fails before the device is gone.
    DetachFsFails,
    /// The next round fails with this disposition; its set stays in the journal.
    RoundFails(Disposition),
    /// The next give back of the rounds is refused.
    GiveBackFails,
    /// The next shed of a guest's free pages fails with this disposition.
    ShedFails(Disposition),
    /// The next description of a checkpoint answers, then the checkpoint's files go: a relief
    /// that takes a kept copy just after a check of it.
    FilesGoAfterDescribe,
    /// The next cut of disks ends with this disposition after the guest was stopped for it.
    CutFails(Disposition),
    /// The next call that runs a stopped guest again is not answered.
    ResumeFails,
    /// The next adoption hears nothing of the VMM, which proves nothing. One that is to end is
    /// bound all the same.
    AdoptUnanswered,
    /// The next adoption proves that the VMM is not the one expected.
    AdoptRefused,
    /// The next look at the run directories fails.
    DiscoverFails,
    /// The next held guest runs again, and the call that asked for it hears nothing.
    ResumeUnheard,
    /// The node dies once the next stopped guest runs again, before the call answers.
    NodeDiesOnceResumed,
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
    stopped: bool,
    silent: bool,
    oom_kills: u64,
    unowned: Option<UnownedReason>,
    exit: Arc<ExitSignal>,
    /// The VM was booted and never captured: the one VM an image of every page may capture.
    fresh: bool,
    /// The VM's memory stands on a base a layer lies over: a restore's, or its first image.
    stands_on_memory: bool,
}

#[derive(Debug, Default)]
struct HostState {
    procs: BTreeMap<BackendId, Proc>,
    faults: Vec<FakeFault>,
    /// Captures refuse the memory forms Firecracker refuses.
    firecracker_memory: bool,
    /// The memory form of each capture asked, in order.
    forms: Vec<agentrun_vmm_driver::MemoryForm>,
    /// Each read-ahead asked: the image and its runs.
    read_aheads: Vec<(PathBuf, Vec<agentrun_vmm_driver::ByteRun>)>,
    /// The memory layers each restore over layers was lent: its base, its layers (newest first)
    /// and its run table.
    restored_layers: Vec<(PathBuf, Vec<PathBuf>, Option<PathBuf>)>,
    /// The captures that wrote a guest's memory.
    memory_captures: u64,
    /// A guest writes no page of its memory layer but those that the test writes.
    guests_write_nothing: bool,
    calls: Vec<&'static str>,
    /// The CPU time every VMM reads, in microseconds past its 1 ms start.
    cpu_usec: u64,
    /// The VMs take rounds: the pages each next round copies (1 where none is left).
    rounds: Option<Vec<u64>>,
    /// The sets each VM's journal holds.
    journals: BTreeMap<BackendId, u32>,
    /// The line each create was given after its layout's words.
    boot_lines: Vec<agentrun_vmm_driver::BootLine>,
    /// Hot work: begun, ended, and the most at once.
    hot_work: (u64, u64, u64),
    /// Of each create and each restore asked, in order: whether hot work ran.
    starts_hot: Vec<bool>,
    /// The slot tokens of the jailed processes the stock holds, oldest first.
    pooled: Vec<u64>,
    /// The pooled processes a start claimed: each one's slot token and backend ID.
    claimed: Vec<(u64, BackendId)>,
    /// The slot tokens given back to the network's stock.
    returned_slots: Vec<u64>,
    /// The processes a start gave back.
    given_back: Vec<BackendId>,
    /// The processes a start claimed for its VM.
    started_in: Vec<BackendId>,
    /// The TAP queues each running VMM holds, which a restarted node takes back.
    tap_queues: usize,
    /// The restore format the driver of the next start writes; none, the simulated one.
    format_key: Option<RestoreFormatKey>,
}

/// What the fakes of a node were asked, in one order: the guest, the network, the VMM and the
/// servers of the live mounts.
#[derive(Clone, Debug, Default)]
pub struct Journal(Arc<Mutex<Vec<&'static str>>>);

impl Journal {
    fn push(&self, step: &'static str) {
        self.0.lock().push(step);
    }

    /// The steps since the last call of this.
    pub fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.0.lock())
    }
}

/// The fake host: its VMMs outlive every engine built over it.
#[derive(Clone, Debug, Default)]
pub struct FakeHost {
    pub journal: Journal,
    state: Arc<Mutex<HostState>>,
    pids: Arc<AtomicU64>,
}

impl FakeHost {
    /// The stock holds jailed processes born holding the slots `tokens`.
    pub fn stock_pooled(&self, tokens: &[u64]) {
        self.state.lock().pooled.extend_from_slice(tokens);
    }

    /// The pooled processes claimed so far: each one's slot token and backend ID.
    pub fn pooled_claims(&self) -> Vec<(u64, BackendId)> {
        self.state.lock().claimed.clone()
    }

    /// The slot tokens given back to the network's stock so far.
    pub fn returned_slots(&self) -> Vec<u64> {
        self.state.lock().returned_slots.clone()
    }

    /// The processes a start gave back so far.
    pub fn given_back(&self) -> Vec<BackendId> {
        self.state.lock().given_back.clone()
    }

    /// The number that a guest last wrote into its memory's second page, before a capture of it.
    pub fn memory_written(&self) -> u64 {
        self.state.lock().memory_captures
    }

    /// Every running VMM holds `queues` TAP queues, which a restarted node takes back.
    pub fn hold_tap_queues(&self, queues: usize) {
        self.state.lock().tap_queues = queues;
    }

    /// The next start's driver writes and reads `key`, as after another VMM or host kernel.
    pub fn write_format(&self, key: RestoreFormatKey) {
        self.state.lock().format_key = Some(key);
    }

    /// Runs `during` while no question to the host is answered.
    pub fn unanswered<R>(&self, during: impl FnOnce() -> R) -> R {
        let _held = self.state.lock();
        during()
    }

    /// Every VMM uses `usec` more CPU time.
    pub fn burn_cpu(&self, usec: u64) {
        let mut state = self.state.lock();
        state.cpu_usec = state.cpu_usec.saturating_add(usec);
    }

    /// Captures refuse the memory forms Firecracker refuses: an image of every page only at a
    /// booted VM's first capture, a layer only over memory the VM stands on with its writer in
    /// the chain directory.
    pub fn firecracker_memory(&self) {
        self.state.lock().firecracker_memory = true;
    }

    /// The VMs take rounds, each next one copying the next of `pages`.
    pub fn take_rounds(&self, pages: &[u64]) {
        self.state.lock().rounds = Some(pages.to_vec());
    }

    /// The sets a VM's journal holds.
    pub fn journal(&self, backend: BackendId) -> u32 {
        self.state
            .lock()
            .journals
            .get(&backend)
            .copied()
            .unwrap_or(0)
    }

    /// The memory form of each capture asked so far.
    pub fn memory_forms(&self) -> Vec<agentrun_vmm_driver::MemoryForm> {
        self.state.lock().forms.clone()
    }

    /// Each read-ahead asked so far: the image and its runs.
    pub fn read_aheads(&self) -> Vec<(PathBuf, Vec<agentrun_vmm_driver::ByteRun>)> {
        self.state.lock().read_aheads.clone()
    }

    /// From here on a guest writes no page of its memory layer but those that the test writes.
    pub fn guests_write_nothing(&self) {
        self.state.lock().guests_write_nothing = true;
    }

    /// The memory layers each restore over layers was lent, in order.
    pub fn restored_layers(&self) -> Vec<(PathBuf, Vec<PathBuf>, Option<PathBuf>)> {
        self.state.lock().restored_layers.clone()
    }

    /// Arms a fault for the next call of its kind.
    pub fn inject(&self, fault: FakeFault) {
        self.state.lock().faults.push(fault);
    }

    fn take(&self, matches: impl Fn(&FakeFault) -> bool) -> Option<FakeFault> {
        let mut state = self.state.lock();
        let index = state.faults.iter().position(matches)?;
        Some(state.faults.remove(index))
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
        self.end(backend, oom, ExitStatus::KILLED);
    }

    /// The guest ends itself, as one whose kernel panics does: its VMM exits in order.
    pub fn end_guest(&self, backend: BackendId) {
        self.end(backend, false, ExitStatus::Exited(0));
    }

    fn end(&self, backend: BackendId, oom: bool, status: ExitStatus) {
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
        exit.fire(status);
    }

    /// Notes that a capture stopped a VM's guest, or that it runs again.
    fn stop(&self, backend: BackendId, stopped: bool) {
        if let Some(proc) = self.state.lock().procs.get_mut(&backend) {
            proc.stopped = stopped;
        }
    }

    /// The live VMMs whose guest a capture left stopped.
    pub fn stopped(&self) -> Vec<BackendId> {
        self.state
            .lock()
            .procs
            .values()
            .filter(|proc| proc.state != ProcState::Exited && proc.stopped)
            .map(|proc| proc.backend_id)
            .collect()
    }

    /// Makes a VMM's guest silent or answering.
    pub fn set_silent(&self, backend: BackendId, silent: bool) {
        if let Some(proc) = self.state.lock().procs.get_mut(&backend) {
            proc.silent = silent;
        }
    }

    /// Marks a VMM's claim as one the node cannot verify.
    pub fn disown(&self, backend: BackendId) {
        self.disown_for(backend, Some(UnownedReason::ClaimDoesNotVerify));
    }

    /// Has no trustworthy claim be found of a VMM for `reason`, or its own again.
    pub fn disown_for(&self, backend: BackendId, reason: Option<UnownedReason>) {
        if let Some(proc) = self.state.lock().procs.get_mut(&backend) {
            proc.unowned = reason;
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

    /// The description the VM of `backend` started with.
    pub fn description(&self, backend: BackendId) -> Option<VmDescription> {
        self.state
            .lock()
            .procs
            .get(&backend)
            .map(|proc| proc.description.clone())
    }

    /// Hot work so far: begun, ended, and the most at once.
    pub fn hot_work(&self) -> (u64, u64, u64) {
        self.state.lock().hot_work
    }

    /// Of each VM asked to start so far, in order: whether hot work ran then.
    pub fn starts_hot(&self) -> Vec<bool> {
        self.state.lock().starts_hot.clone()
    }

    fn note_start(&self) {
        let mut state = self.state.lock();
        let hot = state.hot_work.0 > state.hot_work.1;
        state.starts_hot.push(hot);
    }

    /// The line each create was given after its layout's words, in order.
    pub fn boot_lines(&self) -> Vec<agentrun_vmm_driver::BootLine> {
        self.state.lock().boot_lines.clone()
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

/// Seals a drive's writer at a cut's switch as a VMM's engine seals it.
struct Seal(PathBuf);

impl agentrun_chains::DriveUpdater for Seal {
    fn update(
        &mut self,
        update: &agentrun_cow::DriveUpdate,
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        let sealed =
            agentrun_chains::writer::is_sealed(&self.0).map_err(agentrun_error::BoxError::new)?;
        if matches!(update, agentrun_cow::DriveUpdate::Switch { .. }) && !sealed {
            agentrun_chains::writer::seal(&self.0)
                .map(drop)
                .map_err(agentrun_error::BoxError::new)?;
        }
        Ok(())
    }

    fn serves(&mut self, file: &std::path::Path) -> agentrun_chains::Served {
        agentrun_chains::served_by_seal(&self.0, file)
    }
}

/// The root drive a local assembly laid out for a VM of `description`: its writer in a chain
/// directory that attaches it by the link `d<index>`. None for a VM whose root is no such drive.
pub fn laid_out_root(description: &VmDescription) -> Option<agentrun_chains::Drive> {
    let layout = description.layout();
    let slot = layout.drive(agentrun_vmm_ir::DriveRole::TemplateDisk)?;
    let dir = slot.path.as_path().parent()?;
    let index = u32::try_from(slot.index).ok()?;
    let link = dir.join(format!("d{index}"));
    fs::symlink_metadata(&link).ok()?;
    Some(agentrun_chains::Drive::new(
        agentrun_chains::VmDir::at(dir),
        index,
        &link,
    ))
}

/// A cut of `drive`: its writer sealed and the guest moved to a new writer over it, the sealed
/// delta named after `op`.
pub fn cut_drive(
    drive: &agentrun_chains::Drive,
    op: OperationId,
) -> std::result::Result<agentrun_vmm_driver::RootCut, String> {
    let text = |error: agentrun_chains::ChainError| error.to_string();
    let dir = drive.vm().path().to_path_buf();
    let writer = dir.join(drive.writer_name().map_err(text)?);
    let cut = agentrun_chains::Cut::run(
        drive,
        &agentrun_chains::names::sealed_name(&format!("cut-{op}"), drive.index(), None),
        false,
        &mut Seal(writer),
    )
    .map_err(text)?;
    let path = |name: &str| {
        agentrun_vmm_ir::HostPath::from_path(&dir.join(name)).map_err(|e| e.to_string())
    };
    Ok(agentrun_vmm_driver::RootCut {
        drive: drive.index(),
        sealed: path(&cut.sealed)?,
        writer: path(&cut.child)?,
    })
}

/// A cut of a fake VM's root: its chain under `fake-deltas/<backend id>/` of the system
/// directory, over a sparse base of 1 GiB that states an ext4 filesystem, made at its first cut;
/// the writer is sealed as a VMM's engine seals it and the guest moves to a new writer.
pub fn fake_cut(
    system_dir: &Path,
    backend: BackendId,
    op: OperationId,
) -> std::result::Result<agentrun_vmm_driver::RootCut, String> {
    let text = |error: agentrun_chains::ChainError| error.to_string();
    let dir = system_dir.join("fake-deltas").join(backend.to_string());
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let drive = agentrun_chains::Drive::new(
        agentrun_chains::VmDir::at(&dir),
        0,
        &dir.join("drive-0.link"),
    );
    if fs::symlink_metadata(drive.link()).is_err() {
        // A test may lay the base out first: a disk of its own.
        let base = dir.join("base.img");
        if !base.exists() {
            let mut superblock = [0u8; 1024];
            superblock[0x18..0x1C].copy_from_slice(&2u32.to_le_bytes());
            superblock[0x38..0x3A].copy_from_slice(&0xEF53u16.to_le_bytes());
            fs::File::create(&base)
                .and_then(|file| {
                    file.set_len(1 << 30)?;
                    std::os::unix::fs::FileExt::write_all_at(&file, &superblock, 1024)
                })
                .map_err(|error| error.to_string())?;
        }
        drive
            .create(
                agentrun_chains::BaseSource::File(&base),
                1 << 30,
                agentrun_chains::WriterOptions::default(),
            )
            .map_err(text)?;
    }
    cut_drive(&drive, op)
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
    /// A held capture taken after rounds: its own file holds only the pages written since
    /// their last set, as Firecracker writes it.
    #[serde(default)]
    diff: bool,
}

/// The fake driver over a host.
#[derive(Debug)]
pub struct FakeDriver {
    host: FakeHost,
    key: OwnerKey,
    system_dir: PathBuf,
    matrix: CapabilityMatrix,
    format_key: RestoreFormatKey,
    templates: Mutex<CpuTemplateSet>,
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
        let format_key = host.state.lock().format_key.clone();
        FakeDriver {
            host,
            key,
            system_dir: system_dir.to_path_buf(),
            matrix,
            format_key: format_key.unwrap_or_else(|| RestoreFormatKey::simulated().unwrap()),
            templates: Mutex::new(derived_set(b"fake")),
            start: u64::from_be_bytes(Uuid::now_v7().as_bytes()[8..].try_into().unwrap()),
            sequence: AtomicU64::new(1),
        }
    }

    fn call(&self, name: &'static str) {
        self.host.state.lock().calls.push(name);
        if !matches!(name, "discover" | "adopt") {
            self.host.journal.push(name);
        }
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
                stopped: false,
                silent,
                oom_kills: 0,
                unowned: None,
                exit: Arc::new(exit),
                fresh: state == ProcState::Running,
                stands_on_memory: false,
            },
        );
        FakeVm { backend_id, pid }
    }

    /// Refuses a capture's memory form where Firecracker does and records the form asked.
    fn check_form(
        &self,
        vm: &FakeVm,
        operation: &'static str,
        memory: agentrun_vmm_driver::MemoryForm,
    ) -> Result<(), DriverError> {
        use agentrun_vmm_driver::MemoryForm;
        let mut state = self.host.state.lock();
        state.forms.push(memory);
        if !state.firecracker_memory {
            return Ok(());
        }
        let Some(proc) = state.procs.get(&vm.backend_id) else {
            return Ok(());
        };
        match memory {
            MemoryForm::Image if !proc.fresh => Err(DriverError::unsupported(
                operation,
                "an image holds every page only at a booted guest's first capture",
            )),
            MemoryForm::Layered if !proc.stands_on_memory => Err(DriverError::unsupported(
                operation,
                "the guest's memory stands on no base",
            )),
            MemoryForm::Layered => {
                let writer = proc
                    .description
                    .layout()
                    .drives()
                    .iter()
                    .filter(|slot| !slot.read_only)
                    .find_map(|slot| {
                        fs::canonicalize(slot.path.as_path())
                            .ok()?
                            .parent()
                            .map(|dir| dir.join("memory.cow"))
                    });
                if let Some(writer) = writer.filter(|writer| writer.is_file()) {
                    if state.guests_write_nothing {
                        return Ok(());
                    }
                    // The guest wrote its second page since the capture before.
                    state.memory_captures += 1;
                    let mut page = [0u8; 4096];
                    page[..8].copy_from_slice(&state.memory_captures.to_le_bytes());
                    let file = fs::File::options()
                        .read(true)
                        .write(true)
                        .open(&writer)
                        .unwrap();
                    let io = agentrun_cow::PositionalIo::new(file.try_clone().unwrap());
                    let header = agentrun_cow::file::read_header(&io).unwrap();
                    // A writer owns the blocks that its file has bytes for.
                    let at = header.layout().block_offset(1);
                    std::os::unix::fs::FileExt::write_all_at(&file, &page, at).unwrap();
                    Ok(())
                } else {
                    Err(DriverError::failed(
                        operation,
                        Disposition::NotApplied,
                        "no memory writer stands",
                    ))
                }
            }
            _ => Ok(()),
        }
    }

    /// A capture of `memory` stood: the VM is no longer fresh; a first image the VM runs on
    /// over is the memory it stands on.
    fn captured(&self, vm: &FakeVm, memory: agentrun_vmm_driver::MemoryForm, runs_on: bool) {
        if let Some(proc) = self.host.state.lock().procs.get_mut(&vm.backend_id) {
            if proc.fresh && runs_on && memory == agentrun_vmm_driver::MemoryForm::Image {
                proc.stands_on_memory = true;
            }
            proc.fresh = false;
        }
    }

    fn write_checkpoint(&self, vm: &FakeVm, dir: &Path) -> (Capture, VmDescription) {
        let (template, description) = {
            let state = self.host.state.lock();
            let proc = &state.procs[&vm.backend_id];
            (proc.template.clone(), proc.description.clone())
        };
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(MEMORY_FILE), b"memory").unwrap();
        let captures = {
            let mut state = self.host.state.lock();
            // A capture in layers wrote the guest's page into its layer before, and has no image
            // of its own.
            let layered = state.forms.last() == Some(&agentrun_vmm_driver::MemoryForm::Layered);
            if !layered {
                state.memory_captures += 1;
            }
            (state.firecracker_memory && !layered).then_some(state.memory_captures)
        };
        if let Some(captures) = captures {
            // The guest's memory, holes past the bytes written: a base a layer lies over. It wrote
            // its second page since the capture before.
            use std::os::unix::fs::FileExt;
            let memory = fs::OpenOptions::new()
                .write(true)
                .open(dir.join(MEMORY_FILE))
                .unwrap();
            let len = description.memory_bytes().div_ceil(4096) * 4096;
            memory.set_len(len).unwrap();
            if len > 4096 {
                memory.write_all_at(&captures.to_le_bytes(), 4096).unwrap();
            }
        }
        let bytes = serde_json::to_vec(&FakeCheckpoint {
            template,
            description: description.clone(),
            diff: false,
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

    /// A stopped guest runs, then its capture's files go.
    fn runs_again(&self, vm: &FakeVm, dir: &Path) {
        self.host.stop(vm.backend_id, false);
        if self
            .host
            .take(|fault| *fault == FakeFault::NodeDiesOnceResumed)
            .is_some()
        {
            std::panic::resume_unwind(Box::new(crate::kp::Crash));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    fn read_checkpoint(dir: &Path) -> Option<FakeCheckpoint> {
        serde_json::from_slice(&fs::read(dir.join(CHECKPOINT_FILE)).ok()?).ok()
    }

    /// Marks the checkpoint the fake driver wrote in `dir` as a diff over rounds, as a held
    /// capture taken after rounds holds its memory.
    pub fn mark_diff(dir: &Path) {
        let mut checkpoint = FakeDriver::read_checkpoint(dir).unwrap();
        checkpoint.diff = true;
        fs::write(
            dir.join(CHECKPOINT_FILE),
            serde_json::to_vec(&checkpoint).unwrap(),
        )
        .unwrap();
    }

    /// The VM a checkpoint the fake driver wrote in `dir` saved.
    pub fn saved_vm(dir: &Path) -> Option<VmDescription> {
        FakeDriver::read_checkpoint(dir).map(|checkpoint| checkpoint.description)
    }

    /// Moves each drive of the VM's chains that the capture into `dir` left on a sealed writer.
    fn move_drives_on(
        &self,
        vm: &FakeVm,
        dir: &Path,
        operation: &'static str,
    ) -> Result<(), DriverError> {
        let refused = |error: String| {
            agentrun_vmm_driver::DriverError::failed(operation, Disposition::NotApplied, error)
        };
        let hold = agentrun_chains::names::hold_of_checkpoint(dir)
            .ok_or_else(|| refused(format!("{} names no hold", dir.display())))?;
        let Some(description) = self.vm_description(vm) else {
            return Ok(());
        };
        for slot in description.layout().drives() {
            let (false, Some(dir), Ok(index)) = (
                slot.read_only,
                slot.path.as_path().parent(),
                u32::try_from(slot.index),
            ) else {
                continue;
            };
            let vm_dir = agentrun_chains::VmDir::at(dir);
            let drive = agentrun_chains::Drive::new(
                vm_dir.clone(),
                index,
                &vm_dir.file(&format!("d{index}")),
            );
            // A layout with no chain has no writer to move.
            let Ok(writer) = drive.writer_name() else {
                continue;
            };
            let writer = dir.join(writer);
            if agentrun_chains::writer::is_sealed(&writer).is_err() {
                continue;
            }
            agentrun_chains::Cut::move_on(&drive, &hold, &mut Seal(writer))
                .map_err(|error| refused(error.to_string()))?;
        }
        Ok(())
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

/// Whether `a` and `b` name one file: the same path, or the same device and inode.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    a == b
        || matches!(
            (fs::metadata(a), fs::metadata(b)),
            (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino())
        )
}

impl Driver for FakeDriver {
    type Vm = FakeVm;

    fn begin_hot_work(&self) {
        let mut state = self.host.state.lock();
        let (begun, ended, most) = state.hot_work;
        let begun = begun + 1;
        state.hot_work = (begun, ended, most.max(begun - ended));
    }

    fn end_hot_work(&self) {
        let mut state = self.host.state.lock();
        state.hot_work.1 += 1;
    }

    fn capabilities(&self) -> &CapabilityMatrix {
        &self.matrix
    }

    fn claim_pooled(
        &self,
        _op: OperationId,
        shape: agentrun_vmm_ir::JailShape,
        take: &dyn Fn(u64) -> bool,
    ) -> Option<BackendId> {
        if shape.network != agentrun_vmm_ir::JailNetwork::Jailed {
            return None;
        }
        let token = {
            let mut state = self.host.state.lock();
            if state.pooled.is_empty() {
                return None;
            }
            state.pooled.remove(0)
        };
        if !take(token) {
            self.host.state.lock().returned_slots.push(token);
            return None;
        }
        let backend_id = BackendId::new(
            BackendKind::Firecracker,
            self.start,
            self.sequence.fetch_add(1, Ordering::SeqCst),
        )
        .ok()?;
        self.host.state.lock().claimed.push((token, backend_id));
        Some(backend_id)
    }

    fn give_back_process(
        &self,
        _op: OperationId,
        backend_id: BackendId,
    ) -> agentrun_vmm_driver::GivenBack {
        let mut state = self.host.state.lock();
        if state.started_in.contains(&backend_id) {
            return agentrun_vmm_driver::GivenBack::Claimed;
        }
        state.given_back.push(backend_id);
        agentrun_vmm_driver::GivenBack::Ended
    }

    fn restore_format_key(&self) -> RestoreFormatKey {
        self.format_key.clone()
    }

    /// A catalog is qualified on a host that has RDSEED (`cpuid(0x7,0,ebx)` bit 18) and nothing
    /// else.
    fn cpu_templates(
        &self,
        catalog: Option<&CpuTemplateCatalog>,
    ) -> agentrun_vmm_driver::Result<CpuTemplateSet> {
        let set = match catalog {
            None => derived_set(b"fake"),
            Some(catalog) => {
                let host = agentrun_vmm_driver::cpu_template::CpuTemplate::new().with_cpuid_value(
                    agentrun_vmm_driver::cpu_template::CpuidKey::new(
                        7,
                        0,
                        agentrun_vmm_driver::cpu_template::Register::Ebx,
                    ),
                    1 << 18,
                );
                agentrun_vmm_driver::cpu_template::qualify(catalog, Some(&host))?
            }
        };
        *self.templates.lock() = set.clone();
        Ok(set)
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

    fn tap_queues(&self, vm: &FakeVm) -> agentrun_vmm_driver::Result<Vec<std::os::fd::OwnedFd>> {
        let state = self.host.state.lock();
        if !state.procs.contains_key(&vm.backend_id) {
            return Ok(Vec::new());
        }
        Ok((0..state.tap_queues)
            .map(|_| std::os::fd::OwnedFd::from(tempfile::tempfile().unwrap()))
            .collect())
    }

    fn vm_usage(&self, vm: &FakeVm) -> Option<agentrun_vmm_driver::UsageRead> {
        let (host, backend_id) = (self.host.clone(), vm.backend_id);
        Some(agentrun_vmm_driver::UsageRead::new(move || {
            let state = host.state.lock();
            let spec = state.procs.get(&backend_id)?.description.spec();
            Some(agentrun_vmm_driver::VmUsage {
                cpu_usec: 1_000 + state.cpu_usec,
                memory_bytes: spec.size.mem_mib() << 20,
                ..agentrun_vmm_driver::VmUsage::default()
            })
        }))
    }

    fn usage_of_all(&self) -> Option<agentrun_vmm_driver::UsageRead> {
        let host = self.host.clone();
        Some(agentrun_vmm_driver::UsageRead::new(move || {
            Some(agentrun_vmm_driver::VmUsage {
                cpu_usec: 1_000 + host.state.lock().cpu_usec,
                memory_bytes: 7 << 20,
                ..agentrun_vmm_driver::VmUsage::default()
            })
        }))
    }

    fn vm_description(&self, vm: &FakeVm) -> Option<VmDescription> {
        self.host
            .state
            .lock()
            .procs
            .get(&vm.backend_id)
            .map(|proc| proc.description.clone())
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
        self.host.note_start();
        (self.host.state.lock().started_in).extend(request.start.process);
        self.host.state.lock().boot_lines.push(request.boot_line);
        if request.start.description.spec().cpu_template != self.templates.lock().pinned {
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

    fn read_ahead(&self, image: &Path, runs: &[agentrun_vmm_driver::ByteRun]) {
        self.host
            .state
            .lock()
            .read_aheads
            .push((image.to_path_buf(), runs.to_vec()));
    }

    fn restore(
        &self,
        _op: OperationId,
        request: RestoreRequest<'_>,
    ) -> agentrun_vmm_driver::Result<FakeVm> {
        self.call("restore");
        self.host.note_start();
        (self.host.state.lock().started_in).extend(request.start.process);
        if matches!(
            request.memory,
            agentrun_vmm_driver::MemorySource::Device { .. }
        ) {
            self.call("restore over a memory device");
        }
        if let agentrun_vmm_driver::MemorySource::Pager { pager, .. } = &request.memory {
            self.call("restore over a pager");
            let refused = |error: BoxError| DriverError::unsupported("restore", error.to_string());
            let vmm = agentrun_vmm_driver::PagedVmm {
                pid: 4_321,
                start_ticks: 99,
                uid: 0,
            };
            let socket = (pager.arrive(vmm, request.start.deadline)).map_err(refused)?;
            assert!(socket.exists());
            (pager.armed(request.start.deadline)).map_err(refused)?;
        }
        let Some(saved) = FakeDriver::read_checkpoint(request.checkpoint) else {
            return Err(DriverError::unsupported("restore", "no checkpoint"));
        };
        // An image that is not there maps nothing, as for the real drivers.
        if let agentrun_vmm_driver::MemorySource::LocalImage { path, .. } = &request.memory {
            std::fs::metadata(path)
                .map_err(|error| DriverError::io("restore", Disposition::NotApplied, error))?;
        }
        // A diff is never mapped as an image or a base, as the real drivers refuse it.
        if let agentrun_vmm_driver::MemorySource::LocalImage { path, .. }
        | agentrun_vmm_driver::MemorySource::Layers { base: path, .. } = &request.memory
            && saved.diff
            && same_file(path, &request.checkpoint.join(MEMORY_FILE))
        {
            return Err(DriverError::unsupported(
                "restore",
                "the checkpoint's memory is a diff",
            ));
        }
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
        if let agentrun_vmm_driver::MemorySource::Layers { base, layers, runs } = &request.memory {
            self.host.state.lock().restored_layers.push((
                base.to_path_buf(),
                layers.to_vec(),
                runs.map(Path::to_path_buf),
            ));
        }
        if let Some(proc) = self.host.state.lock().procs.get_mut(&vm.backend_id) {
            proc.stands_on_memory = matches!(
                request.memory,
                agentrun_vmm_driver::MemorySource::Layers { .. }
            );
        }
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
        self.host.journal.push("resume_restored");
        self.live(vm, "resume_restored")?;
        if let Some(proc) = self.host.state.lock().procs.get_mut(&vm.backend_id) {
            proc.state = ProcState::Running;
        }
        Ok(())
    }

    fn suspend(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.call("suspend");
        self.live(vm, "suspend")
    }

    fn unsuspend(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.call("unsuspend");
        self.live(vm, "unsuspend")?;
        match self
            .host
            .take(|fault| matches!(fault, FakeFault::ResumeFails))
        {
            Some(_) => Err(failed("unsuspend", Disposition::Indeterminate)),
            None => Ok(()),
        }
    }

    fn takes_rounds(&self, vm: &FakeVm) -> bool {
        self.host.state.lock().rounds.is_some() && self.live(vm, "take_round").is_ok()
    }

    fn take_round(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: agentrun_vmm_driver::RoundRequest<'_>,
    ) -> agentrun_vmm_driver::Result<agentrun_vmm_driver::Round> {
        self.call("take_round");
        self.live(vm, "take_round")?;
        if let Some(FakeFault::RoundFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::RoundFails(_)))
        {
            *self
                .host
                .state
                .lock()
                .journals
                .entry(vm.backend_id)
                .or_default() += 1;
            return Err(failed("take_round", disposition));
        }
        // The round's pages at their image offsets: one page of the round's number, past the
        // first round's page of the guest's boot.
        let image = self.host.state.lock().procs[&vm.backend_id]
            .description
            .memory_bytes()
            .div_ceil(4096)
            * 4096;
        let taken = self
            .host
            .state
            .lock()
            .journals
            .get(&vm.backend_id)
            .copied()
            .unwrap_or(0);
        let memory = fs::File::create(request.dir.join("round.memory")).unwrap();
        memory.set_len(image).unwrap();
        std::os::unix::fs::FileExt::write_all_at(
            &memory,
            &[u8::try_from(taken + 1).unwrap_or(u8::MAX); 4096],
            u64::from(taken + 1) * 4096,
        )
        .unwrap();
        let mut state = self.host.state.lock();
        let pages = match state.rounds.as_mut() {
            Some(script) if !script.is_empty() => script.remove(0),
            Some(_) => 1,
            None => return Err(DriverError::unsupported("take_round", "no rounds")),
        };
        let journal = state.journals.entry(vm.backend_id).or_default();
        *journal += 1;
        Ok(agentrun_vmm_driver::Round {
            number: *journal,
            pages,
        })
    }

    fn give_back_rounds(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        self.call("give_back_rounds");
        self.live(vm, "give_back_rounds")?;
        if self
            .host
            .take(|fault| matches!(fault, FakeFault::GiveBackFails))
            .is_some()
        {
            return Err(failed("give_back_rounds", Disposition::NotApplied));
        }
        self.host.state.lock().journals.remove(&vm.backend_id);
        Ok(())
    }

    fn cut_disks(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        cuts: &[agentrun_vmm_driver::DiskCutRequest],
    ) -> agentrun_vmm_driver::Result<Vec<agentrun_vmm_driver::DiskCut>> {
        self.call("cut_disks");
        self.live(vm, "cut_disks")?;
        if let Some(FakeFault::CutFails(disposition)) =
            (self.host).take(|fault| matches!(fault, FakeFault::CutFails(_)))
        {
            return Err(failed("cut_disks", disposition));
        }
        let failed = |error: String| {
            agentrun_vmm_driver::DriverError::failed("cut_disks", Disposition::NotApplied, error)
        };
        let description = self
            .vm_description(vm)
            .ok_or_else(|| failed("the VM has no description".to_owned()))?;
        let layout = description.layout();
        let mut done = Vec::new();
        for cut in cuts {
            let slot = (layout.drives().iter())
                .find(|slot| slot.index == cut.drive)
                .ok_or_else(|| failed(format!("no drive {}", cut.drive)))?;
            let dir = (slot.path.as_path().parent())
                .ok_or_else(|| failed("a drive with no directory".to_owned()))?;
            let index = u32::try_from(slot.index).map_err(|error| failed(error.to_string()))?;
            let vm_dir = agentrun_chains::VmDir::at(dir);
            let drive = agentrun_chains::Drive::new(
                vm_dir.clone(),
                index,
                &vm_dir.file(&format!("d{index}")),
            );
            let text = |error: agentrun_chains::ChainError| failed(error.to_string());
            agentrun_chains::capture::ensure_parent_index(&drive).map_err(text)?;
            let writer = dir.join(drive.writer_name().map_err(text)?);
            let made = agentrun_chains::Cut::run(&drive, &cut.sealed, true, &mut Seal(writer))
                .map_err(text)?;
            let path = |name: &str| {
                agentrun_vmm_ir::HostPath::from_path(&dir.join(name))
                    .map_err(|error| failed(error.to_string()))
            };
            let base = agentrun_chains::base_link(&vm_dir, index);
            done.push(agentrun_vmm_driver::DiskCut {
                drive: cut.drive,
                sealed: path(&made.sealed)?,
                writer: path(&made.child)?,
                size_bytes: slot.size_bytes,
                base: agentrun_vmm_driver::CutBase::File(
                    agentrun_vmm_ir::HostPath::from_path(&base)
                        .map_err(|error| failed(error.to_string()))?,
                ),
                takes_folds: true,
            });
        }
        Ok(done)
    }

    fn cut_root(
        &self,
        op: OperationId,
        vm: &FakeVm,
    ) -> agentrun_vmm_driver::Result<agentrun_vmm_driver::RootCut> {
        self.call("cut_root");
        self.live(vm, "cut_root")?;
        let description = self.vm_description(vm);
        let cut = match description.as_ref().and_then(laid_out_root) {
            Some(drive) => cut_drive(&drive, op),
            None => fake_cut(&self.system_dir, vm.backend_id, op),
        };
        cut.map_err(|error| {
            agentrun_vmm_driver::DriverError::failed("cut_root", Disposition::NotApplied, error)
        })
    }

    fn end(&self, _op: OperationId, vm: &FakeVm) -> agentrun_vmm_driver::Result<()> {
        let exited = self
            .host
            .state
            .lock()
            .procs
            .get(&vm.backend_id)
            .is_none_or(|proc| proc.state == ProcState::Exited);
        if exited {
            return Ok(());
        }
        match self
            .host
            .take(|fault| matches!(fault, FakeFault::KillSurvives | FakeFault::KillOutlived))
        {
            Some(FakeFault::KillSurvives) => Err(failed("end", Disposition::Indeterminate)),
            Some(_) => Ok(()),
            None => {
                self.host.exit(vm.backend_id);
                Ok(())
            }
        }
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

    fn attach_fs(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        _fs: &agentrun_vmm_ir::FsAttachment,
        _socket: agentrun_vmm_driver::BorrowedEndpoint<'_>,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("attach_fs");
        self.live(vm, "attach_fs")
    }

    fn detach_fs(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        _tag: &str,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("detach_fs");
        if self
            .host
            .take(|fault| matches!(fault, FakeFault::DetachFsFails))
            .is_some()
        {
            return Err(failed("detach_fs", Disposition::NotApplied));
        }
        self.live(vm, "detach_fs")
    }

    fn snapshot(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: CaptureRequest<'_>,
    ) -> agentrun_vmm_driver::Result<Capture> {
        self.call("snapshot");
        self.live(vm, "snapshot")?;
        self.check_form(vm, "snapshot", request.memory)?;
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
        capture.memory = request.memory;
        self.captured(vm, request.memory, true);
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
        self.check_form(vm, "checkpoint", request.memory)?;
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
        let (mut capture, _) = self.write_checkpoint(vm, request.dir);
        capture.memory = request.memory;
        self.captured(vm, request.memory, false);
        self.host.stop(vm.backend_id, true);
        Ok(capture)
    }

    fn checkpoint_disks(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        _dir: &Path,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("checkpoint_disks");
        self.live(vm, "checkpoint_disks")?;
        if let Some(FakeFault::CaptureFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CaptureFails(_)))
        {
            if disposition == Disposition::Gone {
                self.host.exit(vm.backend_id);
            }
            return Err(failed("checkpoint_disks", disposition));
        }
        self.host.stop(vm.backend_id, true);
        Ok(())
    }

    fn checkpoint_held(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        request: CaptureRequest<'_>,
    ) -> agentrun_vmm_driver::Result<Capture> {
        self.call("checkpoint_held");
        self.live(vm, "checkpoint_held")?;
        self.check_form(vm, "checkpoint_held", request.memory)?;
        if let Some(FakeFault::CaptureFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CaptureFails(_)))
        {
            if disposition == Disposition::Gone {
                self.host.exit(vm.backend_id);
            }
            return Err(failed("checkpoint_held", disposition));
        }
        let (mut capture, _) = self.write_checkpoint(vm, request.dir);
        // Rounds that stand leave the held capture only the pages written since their last set.
        let rounds = self
            .host
            .state
            .lock()
            .journals
            .get(&vm.backend_id)
            .is_some_and(|taken| *taken > 0);
        if rounds {
            FakeDriver::mark_diff(request.dir);
        }
        capture.form = CaptureForm::Held;
        capture.memory = request.memory;
        self.captured(vm, request.memory, false);
        self.host.stop(vm.backend_id, true);
        Ok(capture)
    }

    fn resume_held(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        capture: &Capture,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("resume_held");
        self.live(vm, "resume_held")?;
        if let Some(FakeFault::CaptureFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::CaptureFails(_)))
        {
            return Err(failed("resume_held", disposition));
        }
        if self
            .host
            .take(|fault| matches!(fault, FakeFault::ResumeFails))
            .is_some()
        {
            return Err(failed("resume_held", Disposition::NotApplied));
        }
        self.move_drives_on(vm, &capture.dir, "resume_held")?;
        if self
            .host
            .take(|fault| *fault == FakeFault::ResumeUnheard)
            .is_some()
        {
            self.host.stop(vm.backend_id, false);
            return Err(failed("resume_held", Disposition::Indeterminate));
        }
        self.runs_again(vm, &capture.dir);
        Ok(())
    }

    fn resume_stopped(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("resume_stopped");
        self.live(vm, "resume_stopped")?;
        if self
            .host
            .take(|fault| matches!(fault, FakeFault::ResumeFails))
            .is_some()
        {
            return Err(failed("resume_stopped", Disposition::NotApplied));
        }
        self.move_drives_on(vm, dir, "resume_stopped")?;
        self.runs_again(vm, dir);
        Ok(())
    }

    fn checkpoint_manifest_file(&self) -> Option<&'static str> {
        Some(CHECKPOINT_FILE)
    }

    fn describe_snapshot(
        &self,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<Option<SnapshotDescription>> {
        let described = FakeDriver::read_checkpoint(dir).map(|checkpoint| SnapshotDescription {
            format_key: self.format_key.clone(),
            memory_bytes: checkpoint.description.memory_bytes(),
            description: checkpoint.description,
            template: checkpoint.template,
        });
        if described.is_some()
            && self
                .host
                .take(|fault| matches!(fault, FakeFault::FilesGoAfterDescribe))
                .is_some()
        {
            let _ = fs::remove_dir_all(dir);
        }
        Ok(described)
    }

    fn memory_image(
        &self,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        let whole = self
            .host
            .state
            .lock()
            .faults
            .iter()
            .any(|fault| matches!(fault, FakeFault::WholeMemory));
        let Some(checkpoint) = FakeDriver::read_checkpoint(dir).filter(|_| whole) else {
            return Ok(None);
        };
        Ok(Some(agentrun_vmm_driver::MemoryImageLayout {
            image: MEMORY_FILE.to_owned(),
            state: CHECKPOINT_FILE.to_owned(),
            page_size: 4096,
            regions: vec![(0, checkpoint.description.memory_bytes())],
            backend: "fake".to_owned(),
            snapshot_format: "fake-v1".to_owned(),
        }))
    }

    fn memory_diff_layout(
        &self,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        // A held capture taken after rounds holds its diff in its own file.
        let Some(checkpoint) = FakeDriver::read_checkpoint(dir).filter(|checkpoint| {
            checkpoint.diff && !dir.join(crate::subsystems::MEMORY_BASE).exists()
        }) else {
            return Ok(None);
        };
        Ok(Some(agentrun_vmm_driver::MemoryImageLayout {
            image: MEMORY_FILE.to_owned(),
            state: CHECKPOINT_FILE.to_owned(),
            page_size: 4096,
            regions: vec![(0, checkpoint.description.memory_bytes())],
            backend: "fake".to_owned(),
            snapshot_format: "fake-v1".to_owned(),
        }))
    }

    fn memory_laid_whole(&self, _op: OperationId, dir: &Path) -> agentrun_vmm_driver::Result<()> {
        self.call("memory_laid_whole");
        let Some(mut checkpoint) =
            FakeDriver::read_checkpoint(dir).filter(|checkpoint| checkpoint.diff)
        else {
            return Err(DriverError::unsupported("memory_laid_whole", "no diff"));
        };
        checkpoint.diff = false;
        fs::write(
            dir.join(CHECKPOINT_FILE),
            serde_json::to_vec(&checkpoint).unwrap(),
        )
        .map_err(|error| DriverError::io("memory_laid_whole", Disposition::NotApplied, error))
    }

    fn memory_layers_layout(
        &self,
        dir: &Path,
    ) -> agentrun_vmm_driver::Result<Option<agentrun_vmm_driver::MemoryImageLayout>> {
        // A checkpoint keeps the base of its layers beside it, as long as the guest's memory.
        let Some(checkpoint) = FakeDriver::read_checkpoint(dir)
            .filter(|_| dir.join(crate::subsystems::MEMORY_BASE).exists())
        else {
            return Ok(None);
        };
        let memory = fs::metadata(dir.join(crate::subsystems::MEMORY_BASE))
            .map(|meta| meta.len())
            .ok()
            .filter(|len| *len > 0)
            .unwrap_or_else(|| checkpoint.description.memory_bytes());
        Ok(Some(agentrun_vmm_driver::MemoryImageLayout {
            image: crate::subsystems::MEMORY_BASE.to_owned(),
            state: CHECKPOINT_FILE.to_owned(),
            page_size: 4096,
            regions: vec![(0, memory)],
            backend: "fake".to_owned(),
            snapshot_format: "fake-v1".to_owned(),
        }))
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

    fn shed(
        &self,
        _op: OperationId,
        vm: &FakeVm,
        _request: agentrun_vmm_driver::ShedRequest,
    ) -> agentrun_vmm_driver::Result<()> {
        self.call("shed");
        self.live(vm, "shed")?;
        if let Some(FakeFault::ShedFails(disposition)) = self
            .host
            .take(|fault| matches!(fault, FakeFault::ShedFails(_)))
        {
            return Err(failed("shed", disposition));
        }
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
        if (self.host.take(|fault| *fault == FakeFault::DiscoverFails)).is_some() {
            return Err(failed("discover", Disposition::NotApplied));
        }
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
            let verifies = proc.claim.verify(&self.key).is_ok();
            let unowned =
                (proc.unowned.clone()).or((!verifies).then_some(UnownedReason::ClaimDoesNotVerify));
            if let Some(reason) = unowned {
                found.unowned.push(UnownedVmm {
                    backend_id: proc.backend_id,
                    run_dir,
                    reason,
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
        let unanswered = |fault: &FakeFault| *fault == FakeFault::AdoptUnanswered;
        if !expect.to_end && self.host.take(unanswered).is_some() {
            return Err(failed("adopt", Disposition::NotApplied));
        }
        let refused = self.host.take(|fault| *fault == FakeFault::AdoptRefused);
        let state = self.host.state.lock();
        let refuse = |reason: &str| DriverError::AdoptionRefused {
            backend_id: found.backend_id.to_string(),
            reason: reason.to_owned(),
            location: snafu::location!(),
        };
        if refused.is_some() {
            return Err(refuse("another process start time"));
        }
        let proc = state
            .procs
            .get(&found.backend_id)
            .filter(|proc| proc.state != ProcState::Exited)
            .ok_or_else(|| refuse("the process is gone"))?;
        if proc.claim.verify(&self.key).is_err()
            || !proc
                .claim
                .names_run(expect.sandbox_id, expect.tenant, expect.generation)
        {
            return Err(refuse("the claim does not name the run"));
        }
        Ok(FakeVm {
            backend_id: proc.backend_id,
            pid: proc.pid,
        })
    }

    fn end_nameless(&self, backend_id: BackendId) -> agentrun_vmm_driver::Result<()> {
        self.call("end_nameless");
        let nameless = (self.host.state.lock().procs.get(&backend_id))
            .is_some_and(|proc| proc.unowned == Some(UnownedReason::NoManifest));
        let survives = self.host.take(|fault| *fault == FakeFault::KillSurvives);
        if !nameless || survives.is_some() {
            return Err(failed("end_nameless", Disposition::NotApplied));
        }
        self.host.exit(backend_id);
        Ok(())
    }

    fn reclaim_pool_leftovers(&self) -> agentrun_vmm_driver::Result<usize> {
        Ok(0)
    }
}

/// What the VMs of a node whose guests are of `os` boot with: a firmware guest's, whose runtime
/// names the one shape 2 vCPUs and 2,048 MiB where its system runs at one, or a kernel guest's.
pub fn guest_base(os: agentrun_vmm_ir::GuestOs) -> crate::GuestBase {
    use agentrun_artifact_format::{
        Architecture, Boot, Firmware, Os, Platform, Runtime, SectorGeometry, VmShape,
    };
    use agentrun_vmm_ir::{GuestArch, GuestBoot, GuestOs, GuestRuntime};
    let firmware = match os {
        GuestOs::Windows => Some((Os::Windows, None)),
        GuestOs::Macos => Some((
            Os::Macos,
            Some(VmShape {
                vcpus: 2,
                memory_mib: 2_048,
            }),
        )),
        GuestOs::Linux | GuestOs::Android => None,
    };
    let root_runtime = firmware.map(|(os, vm_shape)| Runtime {
        platform: Platform {
            os,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: agentrun_identity::ObjectDigest::of_bytes(b"firmware"),
                size_bytes: 8,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
            },
            vm_shape,
        },
    });
    crate::GuestBase {
        runtime: GuestRuntime {
            os,
            architecture: GuestArch::X86_64,
            boot: match root_runtime {
                Some(_) => GuestBoot::Uefi,
                None => GuestBoot::LinuxKernel,
            },
        },
        root_runtime,
        kernel: None,
        boot_args: String::new(),
        kernel_features: agentrun_vmm_driver::KernelFeatures::default(),
        default_size: Size::new(2, 2_048).unwrap(),
        disk_atime: agentrun_vmm_ir::DiskAtime::Noatime,
        free_page_hinting: false,
        network_adapter_profile_version: 1,
    }
}

/// A step of a test in the middle of something that a guest does.
#[derive(Clone)]
pub struct GuestStep(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for GuestStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GuestStep")
    }
}

/// What the fake guest does with hooks, and what it was asked.
#[derive(Clone, Debug, Default)]
pub struct Script {
    /// How long each hook runs, but one that tells a guest that it runs on.
    pub hook_lasts: Duration,
    /// How long a hook runs that tells a guest that it runs on.
    pub going_on_lasts: Duration,
    /// The test's own step in the middle of each hook.
    pub during_hook: Option<GuestStep>,
    /// What each hook comes to that a capture or a start asks; it passes where a test says nothing.
    pub hook_answer: Option<HookOutcome>,
    /// The hooks that a restored guest says it holds; none where the link does not hear it.
    pub says_hooks: Option<agentrun_guest_wire::operations::HookPoints>,
    /// Sandboxes whose `before_checkpoint` hook aborts.
    pub abort_before_checkpoint: Vec<SandboxId>,
    /// An abort of `before_checkpoint` asks for a pause of the disks alone at an expiry.
    pub abort_to_disks_alone: bool,
    /// Every hook the guest ran.
    pub hooks: Vec<(SandboxId, HookPoint, String)>,
    /// Every size the guest was asked to online.
    pub sizes: Vec<(SandboxId, u32, u64)>,
    /// Every seed a restore's guest took.
    pub seeds: Vec<(SandboxId, String)>,
    /// Every binding of a guest's service, in order.
    pub bound: Vec<agentrun_agent_link::ServiceBinding>,
    /// Guests whose service started again and lost its binding.
    pub unbound: Vec<SandboxId>,
    /// The guests' agents know no step of a capture: no freeze, no sync, no trim and no shed.
    pub no_capture_steps: bool,
    /// The restore that each `Ready` was to name.
    pub named: Vec<(SandboxId, Option<String>)>,
    /// The reclaim age each restore's hello carried.
    pub reclaim_ages: Vec<(SandboxId, u64)>,
    /// What the hello of each start, and of each ask of an adopted guest, said of a guest's rest.
    pub settings: Vec<(SandboxId, crate::GuestSettings)>,
    /// What running guests were told of it on a connection of its own.
    pub told: Vec<(SandboxId, crate::GuestSettings)>,
    /// The guests' kernels cannot give back what a hello asks.
    pub refuses_settings: bool,
    /// Guests that disqualify themselves at their next answer.
    pub disqualify: Vec<SandboxId>,
    /// Every live mount a guest mounted: the sandbox and the mount's gateway port.
    pub mounted: Vec<(SandboxId, u16)>,
    /// Every ask for live mounts of servers that replaced others: the sandbox and its key.
    pub replaced: Vec<(SandboxId, String)>,
    /// How many of the next asks for live mounts each guest fails.
    pub fail_mounts: BTreeMap<SandboxId, u32>,
    /// Every strict unmount a guest was asked before a capture: the sandbox and the names.
    pub unmounted: Vec<(SandboxId, Vec<String>)>,
    /// Guests whose live mounts a process holds: their strict unmount refuses.
    pub busy: Vec<SandboxId>,
    /// Every scratch disk a guest mounted, and every one it unmounted strictly: the sandbox
    /// and the disk's name.
    pub blocks: Vec<(SandboxId, String)>,
    pub unmounted_blocks: Vec<(SandboxId, String)>,
    /// Every disk a guest wrote back: the sandbox, the key and the disk's name.
    pub write_backs: Vec<(SandboxId, String, String)>,
    /// What the next write-backs answer in place of success, the first first.
    /// `late` (no answer in time), `old` (an agent that cannot) or `refused`.
    pub write_back_answers: std::collections::VecDeque<&'static str>,
    /// What a guest's write-back runs before it answers: the test's own step in the middle of
    /// a take.
    pub during_write_back: Option<GuestStep>,
    /// Every live filesystem a guest mounted: the sandbox and the tag.
    pub filesystems: Vec<(SandboxId, String)>,
    /// Every live filesystem a guest unmounted strictly before a checkpoint, and every one it
    /// mounted again after its device was attached again: the sandbox and the tag.
    pub unmounted_filesystems: Vec<(SandboxId, String)>,
    pub remounted_filesystems: Vec<(SandboxId, String)>,
    /// Guests whose live filesystems a process holds: their strict unmount refuses.
    pub filesystems_busy: Vec<SandboxId>,
    /// Guests that do not mount a live filesystem again.
    pub filesystems_unmountable: Vec<SandboxId>,
    /// Every mount again after a capture the guest ran on from: the sandbox, its live mounts
    /// and its scratch disks.
    pub mounted_again: Vec<(SandboxId, usize, usize)>,
    /// How many live and toolkit mounts and exports the guests had been asked for as each hook
    /// ran.
    pub mounts_at_hook: Vec<(HookPoint, usize)>,
    /// How many of the next mounts again get no answer.
    pub mount_again_fails: u32,
    /// Every application restart: the sandbox, its key and its environment.
    pub restarts: Vec<(SandboxId, String, BTreeMap<String, String>)>,
    /// Guests whose application does not restart.
    pub fail_restart: Vec<SandboxId>,
    /// How long an application restart takes, whatever its deadline.
    pub restart_takes: Duration,
    /// The map that a guest of a checkpoint holds where the test never saw the guest before.
    pub checkpoint_environment: BTreeMap<String, String>,
    /// Each guest's environment: its epoch, revision and map.
    pub environments: BTreeMap<SandboxId, (String, u64, BTreeMap<String, String>)>,
    /// Every environment delivery that changed a map: the sandbox, its key and its mode.
    pub deliveries: Vec<(SandboxId, String, crate::subsystems::EnvironmentMode)>,
    /// Every read of a guest's environment: the sandbox and its key.
    pub environment_reads: Vec<(SandboxId, String)>,
    /// Each guest's application generation and phase.
    pub applications: BTreeMap<SandboxId, (u64, String)>,
    /// Every memory guard setting: the sandbox and its early kills.
    pub guards: Vec<(SandboxId, bool)>,
    /// Every hand-over of hooks: the sandbox, its key and the hooks.
    pub hooks_set: Vec<(
        SandboxId,
        String,
        agentrun_guest_wire::operations::SetHooksRequest,
    )>,
    /// Guests whose replaced application fails its readiness check.
    pub fail_readiness: Vec<SandboxId>,
    /// How many of the next replacements of an application lose their answers.
    pub lose_replacements: u32,
    /// The outcome of each replacement, by its key.
    pub replacements: BTreeMap<String, crate::subsystems::GuestApplication>,
    /// Every drain of diagnostics: the sandbox and the offer it confirmed.
    pub drains: Vec<(SandboxId, Option<u64>)>,
    /// Every application a boot launched: the sandbox and its argv.
    pub launched: Vec<(SandboxId, Vec<String>)>,
    /// How many live mounts the guests had mounted when a boot launched an application.
    pub mounted_at_launch: Vec<(SandboxId, usize)>,
    /// How many toolkit mounts the guests had when a boot launched an application.
    pub toolkits_at_launch: Vec<(SandboxId, usize)>,
    /// The map each guest held when a boot launched its application.
    pub launch_environments: Vec<(SandboxId, BTreeMap<String, String>)>,
    /// Applications whose readiness probe never passes, by the first argument of their argv.
    pub never_ready: Vec<String>,
    /// The readiness probes asked.
    pub probes: usize,
    /// How many of the next probes do not pass.
    pub unready_probes: usize,
    /// Applications (by their command) that end right after their launch: why, and what each
    /// wrote last.
    pub ends_at_once: BTreeMap<String, (String, String)>,
    /// Every freeze and thaw of a guest's filesystems: the sandbox and whether it froze.
    pub freezes: Vec<(SandboxId, bool)>,
    /// Guests whose agent freezes no filesystem.
    pub no_freeze: Vec<SandboxId>,
    /// Every shed before a capture asked of a guest: the sandbox, whether it drops the page cache,
    /// and each step's bound.
    pub sheds: Vec<(
        SandboxId,
        Vec<agentrun_guest_wire::operations::ReclaimStep>,
        Duration,
    )>,
    /// Every hold of a workload: the sandbox, the paths written back, the budget, and whether the
    /// network still reached their servers.
    pub holds: Vec<(SandboxId, Vec<String>, Duration, bool)>,
    /// The guests whose workload stands still.
    pub held: std::collections::BTreeSet<SandboxId>,
    /// Guests that do not write back in time.
    pub refuses_hold: Vec<SandboxId>,
    /// Requests that would let a workload run on and get no answer.
    pub lost_releases: usize,
    /// Every placeholder a guest placed: the sandbox and its path.
    pub placeholders: Vec<(SandboxId, String)>,
    /// Every toolkit mount a guest mounted: the sandbox, the server, the port and the mount.
    pub toolkits: Vec<(
        SandboxId,
        std::net::IpAddr,
        u16,
        agentrun_guest_wire::operations::ToolkitGuestMount,
    )>,
    /// Every export a guest looked up: the sandbox, its export path and the name.
    pub exported: Vec<(SandboxId, String, String)>,
    /// Every reclaim request: the sandbox, its key and its steps.
    pub reclaims: Vec<(
        SandboxId,
        String,
        Vec<agentrun_guest_wire::operations::ReclaimStep>,
    )>,
    /// The round that every reclaim request named.
    pub trim_rounds: Vec<Option<String>>,
    /// What every reclaim step answers where it is named here; any other answers `ran`.
    pub reclaim_answers: BTreeMap<
        agentrun_guest_wire::operations::ReclaimStep,
        agentrun_guest_wire::operations::ReclaimResult,
    >,
    /// Every command the node ran: the sandbox and its argv.
    pub commands: Vec<(SandboxId, Vec<String>)>,
    /// The same commands whole, with their keys.
    pub execs: Vec<(
        SandboxId,
        String,
        agentrun_guest_wire::operations::ExecRequest,
    )>,
    /// How every command ends; none exits 0.
    pub command_end: Option<crate::subsystems::CommandEnd>,
    /// How the commands of a program end, by the first argument of their argv.
    pub program_ends: BTreeMap<String, crate::subsystems::CommandEnd>,
    /// How the agent's checks of Android end, in their order; each after them finds it ready.
    pub android_checks: VecDeque<crate::subsystems::CommandEnd>,
    /// How the looks for Android's services before a capture end; each after them finds them.
    pub android_looks: VecDeque<crate::subsystems::CommandEnd>,
    /// Every start of an SDK daemon: the sandbox, its key and the metadata document served.
    pub envd_launches: Vec<(SandboxId, String, String)>,
    /// Every initialization of an SDK daemon: the sandbox and its body.
    pub envd_inits: Vec<(SandboxId, String)>,
    /// Guests whose agent does not answer what it holds to its SDK daemon's session.
    pub envd_unread: Vec<SandboxId>,
    /// Guests that booted, by their run's epoch: they hold no variable of the run before.
    pub booted: std::collections::HashSet<(SandboxId, String)>,
    /// Guests whose SDK daemon refuses its initialization (401).
    pub envd_refuses: Vec<SandboxId>,
    /// Every command run through an SDK daemon: the sandbox, the port, the credential, the argv.
    pub sdk_commands: Vec<(SandboxId, u16, String, Vec<String>)>,
    /// How every command of an SDK daemon ends; none exits 0.
    pub sdk_command_end: Option<crate::envd::CommandAnswer>,
    /// What each SDK daemon answers a reading, its status and its body; one of none is silent.
    pub envd_readings: std::collections::HashMap<SandboxId, (u16, String)>,
    /// Every reading asked of an SDK daemon: the sandbox, the port and the credential.
    pub envd_asked: Vec<(SandboxId, u16, String)>,
    /// Every watch of an SDK daemon: the sandbox and its execution.
    pub envd_watches: Vec<(SandboxId, u64)>,
}

/// A fake guest's diagnostic sample of sequence `seq`, taken by the timer.
pub fn fake_sample(seq: u64) -> agentrun_guest_wire::operations::DiagnosticSample {
    serde_json::from_value(serde_json::json!({
        "seq": seq, "at_unix_ms": 1_000 + seq, "uptime_ms": seq, "trigger": "timer",
        "period_ms": 5_000, "top_n": 10, "online_cpus": 1, "load1_milli": 0,
        "load5_milli": 0, "load15_milli": 0, "procs_running": 1, "procs_blocked": 0,
        "process_count": 1, "thread_count": 1, "truncated": false,
        "cpu": {"busy_permille": 900, "iowait_permille": 0, "steal_permille": 0},
        "memory": {"anon_bytes": 1, "available_bytes": 1, "buffers_bytes": 0, "cached_bytes": 0,
            "dirty_bytes": 0, "free_bytes": 1, "mapped_bytes": 0, "page_tables_bytes": 0,
            "shmem_bytes": 0, "slab_bytes": 0, "slab_reclaimable_bytes": 0, "total_bytes": 2,
            "writeback_bytes": 0},
        "guard": {"early_kills": 0, "rescues": 0, "rescued": false, "early_kill": true},
        "top": [], "kills": []
    }))
    .unwrap()
}

/// The epoch of a fake guest's run: its generation.
fn fake_epoch(target: &GuestTarget) -> String {
    format!("{:032x}", target.generation.0)
}

/// A step of the node's session with a guest's SDK daemon, as the fake agent takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvdStep {
    Open,
    Launch,
    /// After the start's answer was sent.
    Launched,
    Environment,
    Initialize,
    /// After the daemon took its initialization.
    Initialized,
    Attach,
    Watch,
}

/// What a fake SDK daemon holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeDaemon {
    /// Its execution in the guest.
    pub execution: u64,
    /// The variables of its last initialization that carried some; none before.
    pub variables: Option<BTreeMap<String, String>>,
    /// The credential it was initialized with last.
    pub credential: Option<String>,
}

type WatchEnded = Box<dyn FnOnce(crate::subsystems::EnvdWatchEnd) + Send>;

/// The SDK daemons of the fake guests, and the node's sessions of them.
#[derive(Default)]
pub struct FakeDaemons {
    /// Each guest's running daemon.
    pub running: std::collections::HashMap<SandboxId, FakeDaemon>,
    /// What the agents answered each start's key with: they answer it so again.
    answered: std::collections::HashMap<(SandboxId, String), (u64, bool)>,
    started: u64,
    watches: Vec<(SandboxId, u64, WatchEnded)>,
    /// What happens at the next of a step, once.
    at: Vec<(EnvdStep, Box<dyn FnOnce() + Send>)>,
    /// Every step of every session, in order.
    pub steps: Vec<EnvdStep>,
    /// Sessions opened and not yet gone, in all.
    pub sessions: usize,
}

impl std::fmt::Debug for FakeDaemons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeDaemons")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

/// The fake guest link: a guest answers while its VMM runs and is not silent.
#[derive(Clone, Debug, Default)]
pub struct FakeGuest {
    pub host: FakeHost,
    pub script: Arc<Mutex<Script>>,
    pub daemons: Arc<Mutex<FakeDaemons>>,
    /// The network its live mounts' servers are reached through.
    pub network: Arc<Mutex<std::sync::Weak<FakeNetwork>>>,
}

impl FakeGuest {
    /// Runs `event` when the next session comes to `step`, before the step has its effect.
    pub fn at(&self, step: EnvdStep, event: impl FnOnce() + Send + 'static) {
        self.daemons.lock().at.push((step, Box::new(event)));
    }

    fn step(&self, step: EnvdStep) {
        let event = {
            let mut daemons = self.daemons.lock();
            daemons.steps.push(step);
            let at = daemons.at.iter().position(|(at, _)| *at == step);
            at.map(|at| daemons.at.remove(at).1)
        };
        if let Some(event) = event {
            event();
        }
    }

    /// The SDK daemon of a guest exits: its watches hear it.
    pub fn end_daemon(&self, sandbox: SandboxId) {
        self.daemons.lock().running.remove(&sandbox);
        self.end_watches(sandbox, crate::subsystems::EnvdWatchEnd::Exited);
    }

    /// Every watch of a guest's SDK daemon ends so.
    pub fn end_watches(&self, sandbox: SandboxId, end: crate::subsystems::EnvdWatchEnd) {
        let ended: Vec<WatchEnded> = {
            let mut daemons = self.daemons.lock();
            let (ended, kept) = std::mem::take(&mut daemons.watches)
                .into_iter()
                .partition(|(of, ..)| *of == sandbox);
            daemons.watches = kept;
            let ended: Vec<(SandboxId, u64, WatchEnded)> = ended;
            ended.into_iter().map(|(.., ended)| ended).collect()
        };
        for ended in ended {
            ended(end);
        }
    }

    /// How many watches of a guest's SDK daemon are held.
    pub fn watches_of(&self, sandbox: SandboxId) -> usize {
        let daemons = self.daemons.lock();
        daemons
            .watches
            .iter()
            .filter(|(of, ..)| *of == sandbox)
            .count()
    }

    fn answers(&self, target: &GuestTarget) -> Result<(), GuestError> {
        if self.host.answers(target.backend_id) {
            return Ok(());
        }
        Err(GuestError::Unanswered {
            reason: "the guest is silent".into(),
        })
    }

    /// The daemon of `sandbox` takes `body`, where it runs and does not refuse it.
    fn daemon_takes(&self, sandbox: SandboxId, body: &str) -> crate::subsystems::HttpAnswer {
        let mut script = self.script.lock();
        script.envd_inits.push((sandbox, body.to_owned()));
        let status = if script.envd_refuses.contains(&sandbox) {
            401
        } else {
            if let Some(daemon) = self.daemons.lock().running.get_mut(&sandbox) {
                let body: serde_json::Value = serde_json::from_str(body).unwrap();
                if let Some(variables) = body.get("envVars") {
                    daemon.variables = Some(serde_json::from_value(variables.clone()).unwrap());
                }
                daemon.credential = body["accessToken"].as_str().map(str::to_owned);
            }
            204
        };
        crate::subsystems::HttpAnswer {
            status,
            excerpt: String::new(),
        }
    }
}

/// The node's session of a fake guest's SDK daemon.
struct FakeEnvdSession {
    guest: FakeGuest,
    target: GuestTarget,
    execution: Option<u64>,
}

impl Drop for FakeEnvdSession {
    fn drop(&mut self) {
        self.guest.daemons.lock().sessions -= 1;
    }
}

impl FakeEnvdSession {
    fn runs(&self) -> bool {
        let daemons = self.guest.daemons.lock();
        let running = daemons.running.get(&self.target.sandbox_id);
        self.execution.is_some() && running.map(|daemon| daemon.execution) == self.execution
    }
}

impl crate::subsystems::EnvdSession for FakeEnvdSession {
    fn launch(
        &mut self,
        key: &str,
        again: bool,
        document: &str,
        request: &agentrun_guest_wire::operations::ExecRequest,
        _bound: Duration,
    ) -> Result<crate::subsystems::EnvdLaunch, GuestError> {
        assert_eq!(request.name.as_deref(), Some(crate::envd::ENVD_NAME));
        self.guest.step(EnvdStep::Launch);
        self.guest.answers(&self.target)?;
        let sandbox = self.target.sandbox_id;
        self.guest
            .script
            .lock()
            .envd_launches
            .push((sandbox, key.to_owned(), document.to_owned()));
        let (execution, started) = {
            let mut daemons = self.guest.daemons.lock();
            let known = (sandbox, key.to_owned());
            let answer = match (daemons.answered.get(&known), daemons.running.get(&sandbox)) {
                (Some(answer), _) => *answer,
                (None, Some(running)) => (running.execution, false),
                (None, None) => {
                    let execution = 7 + daemons.started;
                    daemons.started += 1;
                    let daemon = FakeDaemon {
                        execution,
                        ..FakeDaemon::default()
                    };
                    daemons.running.insert(sandbox, daemon);
                    (execution, true)
                }
            };
            daemons.answered.insert(known, answer);
            answer
        };
        self.guest.step(EnvdStep::Launched);
        self.guest.answers(&self.target)?;
        self.execution = Some(execution);
        if again && !self.runs() {
            return Ok(crate::subsystems::EnvdLaunch::Ended);
        }
        Ok(crate::subsystems::EnvdLaunch::Running { execution, started })
    }

    fn attach(&mut self, execution: u64, _bound: Duration) -> Result<bool, GuestError> {
        self.guest.step(EnvdStep::Attach);
        self.guest.answers(&self.target)?;
        self.execution = Some(execution);
        Ok(self.runs())
    }

    fn environment(
        &mut self,
        bound: Duration,
    ) -> Result<crate::subsystems::GuestEnvironment, GuestError> {
        self.guest.step(EnvdStep::Environment);
        if self
            .guest
            .script
            .lock()
            .envd_unread
            .contains(&self.target.sandbox_id)
        {
            return Err(GuestError::Unanswered {
                reason: "the agent is silent".into(),
            });
        }
        self.guest.set_environment(
            &self.target,
            "envd:read",
            &crate::subsystems::EnvironmentDelivery::read(),
            Instant::now() + bound,
        )
    }

    fn initialize(
        &mut self,
        port: u16,
        body: &str,
        _bound: Duration,
    ) -> Result<crate::subsystems::EnvdInit, GuestError> {
        use crate::subsystems::EnvdInit;
        assert_eq!(port, crate::envd::SDK_PORT);
        self.guest.step(EnvdStep::Initialize);
        if self.guest.answers(&self.target).is_err() {
            return Ok(EnvdInit::Lost);
        }
        if !self.runs() {
            return Ok(EnvdInit::Ended("the daemon's last words".to_owned()));
        }
        let answer = self.guest.daemon_takes(self.target.sandbox_id, body);
        self.guest.step(EnvdStep::Initialized);
        Ok(EnvdInit::Answered(answer))
    }

    fn watch(self: Box<Self>, ended: WatchEnded) {
        self.guest.step(EnvdStep::Watch);
        let sandbox = self.target.sandbox_id;
        let execution = self.execution.unwrap();
        let watched = (sandbox, execution);
        self.guest.script.lock().envd_watches.push(watched);
        if self.runs() {
            let mut daemons = self.guest.daemons.lock();
            daemons.watches.push((sandbox, execution, ended));
        } else {
            ended(crate::subsystems::EnvdWatchEnd::Exited);
        }
    }
}

impl GuestAgent for FakeGuest {
    fn bind_service(
        &self,
        target: &GuestTarget,
        binding: &agentrun_agent_link::ServiceBinding,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<agentrun_agent_link::ServiceBound, GuestError> {
        while let Err(silent) = self.answers(target) {
            if cancel.is_cancelled() || Instant::now() >= deadline {
                return Err(silent);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut script = self.script.lock();
        script.bound.push(binding.clone());
        if script.unbound.contains(&target.sandbox_id) {
            return Err(GuestError::Disqualified {
                reason: "the service holds no binding to adopt".into(),
            });
        }
        Ok(agentrun_agent_link::ServiceBound::default())
    }

    fn wait_ready(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError> {
        let restore = hello.restore;
        let named = (target.sandbox_id, expected.restored.clone());
        self.script.lock().named.push(named);
        if restore.is_none() {
            let booted = (target.sandbox_id, fake_epoch(target));
            self.script.lock().booted.insert(booted);
            self.daemons.lock().running.remove(&target.sandbox_id);
        }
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
                if let Some(restore) = restore {
                    let mut script = self.script.lock();
                    script
                        .seeds
                        .push((target.sandbox_id, restore.seed.machine_id.clone()));
                    script
                        .reclaim_ages
                        .push((target.sandbox_id, restore.reclaim_min_age_ms));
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

    fn wait_ready_timed(
        &self,
        target: &GuestTarget,
        hello: crate::subsystems::GuestHello<'_>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<(HelloAck, crate::subsystems::ReadyParts), GuestError> {
        let ack = self.wait_ready(target, hello, expected, deadline, cancel)?;
        let parts = crate::subsystems::ReadyParts {
            hooks: self.script.lock().says_hooks,
            ..Default::default()
        };
        Ok((ack, parts))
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
        bound: Duration,
    ) -> Result<HookOutcome, GuestError> {
        let lasts = match point {
            HookPoint::SourceResumed => self.script.lock().going_on_lasts,
            _ => self.script.lock().hook_lasts,
        };
        std::thread::sleep(lasts.min(bound));
        let step = self.script.lock().during_hook.clone();
        if let Some(step) = step {
            (step.0)();
        }
        let mut script = self.script.lock();
        self.host.journal.push(match point {
            HookPoint::BeforeCheckpoint => "guest: before_checkpoint",
            HookPoint::AfterRestore => "guest: after_restore",
            HookPoint::SourceResumed => "guest: source_resumed",
        });
        let mounts = script.mounted.len() + script.toolkits.len() + script.exported.len();
        script.mounts_at_hook.push((point, mounts));
        script
            .hooks
            .push((target.sandbox_id, point, key.to_owned()));
        if point != HookPoint::SourceResumed
            && let Some(answer) = &script.hook_answer
        {
            return Ok(answer.clone());
        }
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
        target: &GuestTarget,
        steps: &[agentrun_guest_wire::operations::ReclaimStep],
        bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        if self.script.lock().no_capture_steps {
            return Err(GuestError::Unsupported {
                reason: "a step of a capture".into(),
            });
        }
        self.script
            .lock()
            .sheds
            .push((target.sandbox_id, steps.to_vec(), bound));
        Ok(Vec::new())
    }

    fn hold_workload(
        &self,
        target: &GuestTarget,
        _key: &str,
        paths: &[String],
        budget: Duration,
    ) -> Result<(), GuestError> {
        let sandbox = target.sandbox_id;
        let network = self.network.lock().upgrade();
        let is_reached = network.is_none_or(|network| !network.held.lock().contains(&sandbox));
        self.host.journal.push("guest: hold");
        let mut script = self.script.lock();
        script
            .holds
            .push((sandbox, paths.to_vec(), budget, is_reached));
        // The answer of a refusal may be the lost one: the caller cannot tell.
        script.held.insert(sandbox);
        if script.refuses_hold.contains(&sandbox) {
            return Err(GuestError::Unanswered {
                reason: "sync_overran: a mount's server did not take its pages in time".into(),
            });
        }
        Ok(())
    }

    fn release_workload(
        &self,
        target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<bool, GuestError> {
        self.host.journal.push("guest: run on");
        let mut script = self.script.lock();
        if script.lost_releases > 0 {
            script.lost_releases -= 1;
            return Err(GuestError::Unanswered {
                reason: "no answer".into(),
            });
        }
        Ok(script.held.remove(&target.sandbox_id))
    }

    fn reclaim(
        &self,
        target: &GuestTarget,
        key: &str,
        request: &agentrun_guest_wire::ReclaimGuestRequest,
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        if self.script.lock().no_capture_steps {
            return Err(GuestError::Unsupported {
                reason: "a step of a capture".into(),
            });
        }
        let mut script = self.script.lock();
        script
            .reclaims
            .push((target.sandbox_id, key.to_owned(), request.steps.clone()));
        script.trim_rounds.push(request.trim_round.clone());
        Ok(request
            .steps
            .iter()
            .map(|step| agentrun_guest_wire::operations::ReclaimStepOutcome {
                step: *step,
                outcome: script
                    .reclaim_answers
                    .get(step)
                    .copied()
                    .unwrap_or(agentrun_guest_wire::operations::ReclaimResult::Ran),
                elapsed_ms: 0,
                bytes: None,
            })
            .collect())
    }

    fn run_exec(
        &self,
        target: &GuestTarget,
        key: &str,
        exec: agentrun_guest_wire::operations::ExecRequest,
        _bound: Duration,
    ) -> Result<crate::subsystems::CommandEnd, GuestError> {
        let mut script = self.script.lock();
        let checked = match exec.argv.get(1).map(String::as_str) {
            Some("--android-ready") => script.android_checks.pop_front(),
            Some("--android-serving") => script.android_looks.pop_front(),
            _ => None,
        };
        let end = checked.or_else(|| {
            (exec.argv.first())
                .and_then(|program| script.program_ends.get(program))
                .or(script.command_end.as_ref())
                .cloned()
        });
        script.commands.push((target.sandbox_id, exec.argv.clone()));
        script.execs.push((target.sandbox_id, key.to_owned(), exec));
        Ok(end.unwrap_or(crate::subsystems::CommandEnd::Exited {
            exit_code: 0,
            stderr: String::new(),
        }))
    }

    fn freeze_filesystems(
        &self,
        target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        if self.script.lock().no_capture_steps {
            return Err(GuestError::Unsupported {
                reason: "a step of a capture".into(),
            });
        }
        let mut script = self.script.lock();
        if script.no_freeze.contains(&target.sandbox_id) {
            return Err(GuestError::Unanswered {
                reason: "this guest does not run `quiesce_guest` yet".into(),
            });
        }
        script.freezes.push((target.sandbox_id, true));
        Ok(())
    }

    fn thaw_filesystems(
        &self,
        target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        self.script.lock().freezes.push((target.sandbox_id, false));
        Ok(())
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

    fn mount_live(
        &self,
        target: &GuestTarget,
        mounts: &[agentrun_mounts::live::GuestLiveMount],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.host.journal.push("guest: mount");
        let mut script = self.script.lock();
        if let Some(left) = script.fail_mounts.get_mut(&target.sandbox_id)
            && *left > 0
        {
            *left -= 1;
            return Err(GuestError::Unanswered {
                reason: "the volume's server does not answer".to_owned(),
            });
        }
        for mount in mounts {
            script.mounted.push((target.sandbox_id, mount.gateway_port));
        }
        // What a capture stopped runs on once it has its mounts.
        script.held.remove(&target.sandbox_id);
        Ok(())
    }

    fn mount_live_of_new_servers(
        &self,
        target: &GuestTarget,
        key: &str,
        mounts: &[agentrun_mounts::live::GuestLiveMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        self.script
            .lock()
            .replaced
            .push((target.sandbox_id, key.to_owned()));
        self.mount_live(target, mounts, deadline)
    }

    fn unmount_live(
        &self,
        target: &GuestTarget,
        _key: &str,
        _generation: u64,
        names: &[String],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.host.journal.push("guest: unmount");
        let mut script = self.script.lock();
        if script.busy.contains(&target.sandbox_id) {
            return Err(GuestError::Failed {
                error: BoxError::new(crate::error::EngineError::invalid(
                    "the live mount data is held by pid 7 (sh)",
                )),
            });
        }
        script.unmounted.push((target.sandbox_id, names.to_vec()));
        Ok(())
    }

    fn mount_filesystems(
        &self,
        target: &GuestTarget,
        _generation: u64,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let mut script = self.script.lock();
        for fs in filesystems {
            script.filesystems.push((target.sandbox_id, fs.tag.clone()));
        }
        Ok(())
    }

    fn unmount_filesystems(
        &self,
        target: &GuestTarget,
        _key: &str,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let mut script = self.script.lock();
        if script.filesystems_busy.contains(&target.sandbox_id) {
            return Err(GuestError::Unanswered {
                reason: "busy: held by pid 9".to_owned(),
            });
        }
        for fs in filesystems {
            script
                .unmounted_filesystems
                .push((target.sandbox_id, fs.tag.clone()));
        }
        Ok(())
    }

    fn remount_filesystems(
        &self,
        target: &GuestTarget,
        _key: &str,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let mut script = self.script.lock();
        if script.filesystems_unmountable.contains(&target.sandbox_id) {
            return Err(GuestError::Unanswered {
                reason: "the filesystem's device is absent".to_owned(),
            });
        }
        for fs in filesystems {
            script
                .remounted_filesystems
                .push((target.sandbox_id, fs.tag.clone()));
        }
        Ok(())
    }

    fn write_back_block(
        &self,
        target: &GuestTarget,
        key: &str,
        name: Option<&str>,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let (answer, during) = {
            let mut script = self.script.lock();
            script.write_backs.push((
                target.sandbox_id,
                key.to_owned(),
                name.unwrap_or("root").to_owned(),
            ));
            (
                script.write_back_answers.pop_front(),
                script.during_write_back.clone(),
            )
        };
        if let Some(during) = during {
            (during.0)();
        }
        match answer {
            None => Ok(()),
            Some("late") => Err(GuestError::Unanswered {
                reason: "no answer within the bound".to_owned(),
            }),
            Some("old") => Err(GuestError::Unsupported {
                reason: "write_back_block needs wire 1.5".to_owned(),
            }),
            Some(_) => Err(GuestError::Failed {
                error: BoxError::new(crate::error::EngineError::invalid(
                    "another filesystem is mounted over /work",
                )),
            }),
        }
    }

    fn mount_block(
        &self,
        target: &GuestTarget,
        request: &agentrun_guest_wire::operations::MountBlockRequest,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.script
            .lock()
            .blocks
            .push((target.sandbox_id, request.name.clone()));
        Ok(())
    }

    fn unmount_block(
        &self,
        target: &GuestTarget,
        _key: &str,
        request: &agentrun_guest_wire::operations::UnmountBlockRequest,
        _deadline: Instant,
    ) -> Result<Option<String>, GuestError> {
        let mut script = self.script.lock();
        if script.busy.contains(&target.sandbox_id) {
            return Err(GuestError::Failed {
                error: BoxError::new(crate::error::EngineError::invalid(
                    "the scratch disk is held by pid 9 (make)",
                )),
            });
        }
        script
            .unmounted_blocks
            .push((target.sandbox_id, request.name.clone()));
        Ok(Some(format!("/dev/vd-{}", request.name)))
    }

    fn mount_again(
        &self,
        target: &GuestTarget,
        _key: &str,
        live: &[agentrun_mounts::live::GuestLiveMount],
        blocks: &[agentrun_guest_wire::operations::MountBlockRequest],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.host.journal.push("guest: mount again");
        let mut script = self.script.lock();
        if script.mount_again_fails > 0 {
            script.mount_again_fails -= 1;
            return Err(GuestError::Unanswered {
                reason: "the agent mounts nothing now".to_owned(),
            });
        }
        script
            .mounted_again
            .push((target.sandbox_id, live.len(), blocks.len()));
        Ok(())
    }

    fn place_placeholders(
        &self,
        target: &GuestTarget,
        paths: &[String],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let mut script = self.script.lock();
        for path in paths {
            script.placeholders.push((target.sandbox_id, path.clone()));
        }
        Ok(())
    }

    fn mount_toolkits(
        &self,
        target: &GuestTarget,
        port: u16,
        mounts: &[agentrun_guest_wire::operations::ToolkitGuestMount],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        let Some(gateway) = target.gateway else {
            return Err(GuestError::Unanswered {
                reason: "no gateway".to_owned(),
            });
        };
        self.host.journal.push("guest: mount toolkits");
        let mut script = self.script.lock();
        for mount in mounts {
            script
                .toolkits
                .push((target.sandbox_id, gateway, port, mount.clone()));
        }
        Ok(())
    }

    fn mount_export(
        &self,
        target: &GuestTarget,
        _port: u16,
        path: &str,
        name: &str,
        _key: &str,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.script
            .lock()
            .exported
            .push((target.sandbox_id, path.to_owned(), name.to_owned()));
        Ok(())
    }

    fn restart_application(
        &self,
        target: &GuestTarget,
        key: &str,
        environment: &BTreeMap<String, String>,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        self.host.journal.push("guest: restart the application");
        let mut script = self.script.lock();
        script
            .restarts
            .push((target.sandbox_id, key.to_owned(), environment.clone()));
        if script.fail_restart.contains(&target.sandbox_id) {
            return Err(GuestError::Unanswered {
                reason: "the application did not become ready".to_owned(),
            });
        }
        let takes = script.restart_takes;
        drop(script);
        std::thread::sleep(takes);
        Ok(())
    }

    fn set_environment(
        &self,
        target: &GuestTarget,
        key: &str,
        delivery: &crate::subsystems::EnvironmentDelivery,
        _deadline: Instant,
    ) -> Result<crate::subsystems::GuestEnvironment, GuestError> {
        use crate::subsystems::EnvironmentMode;
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        if *delivery != crate::subsystems::EnvironmentDelivery::read() {
            self.host.journal.push("guest: environment");
        }
        let epoch = fake_epoch(target);
        let mut script = self.script.lock();
        let booted = script.booted.contains(&(target.sandbox_id, epoch.clone()));
        let first = match booted {
            true => BTreeMap::new(),
            false => script.checkpoint_environment.clone(),
        };
        let held = script
            .environments
            .entry(target.sandbox_id)
            .or_insert_with(|| (epoch.clone(), 0, first))
            .clone();
        let (held_epoch, held_revision, held_map) = if held.0 == epoch {
            held
        } else {
            // A new run of the guest starts a new epoch; a restored one keeps its map.
            let map = if booted { BTreeMap::new() } else { held.2 };
            let held = (epoch.clone(), 0, map);
            script.environments.insert(target.sandbox_id, held.clone());
            held
        };
        if delivery.mode == EnvironmentMode::Read {
            script
                .environment_reads
                .push((target.sandbox_id, key.to_owned()));
            return Ok(crate::subsystems::GuestEnvironment {
                epoch: held_epoch,
                revision: held_revision,
                entries: held_map,
                reader_gid: None,
            });
        }
        if delivery
            .epoch
            .as_ref()
            .is_some_and(|asked| *asked != held_epoch)
        {
            return Err(GuestError::Disqualified {
                reason: "another guest run".into(),
            });
        }
        let map = match delivery.mode {
            EnvironmentMode::Merge => {
                let mut map = held_map.clone();
                map.extend(delivery.entries.clone());
                map
            }
            _ => delivery.entries.clone(),
        };
        let revision = delivery.revision.unwrap_or(held_revision + 1);
        if revision < held_revision || (revision == held_revision && map != held_map) {
            return Err(GuestError::Disqualified {
                reason: "a revision the guest does not take".into(),
            });
        }
        script.environments.insert(
            target.sandbox_id,
            (held_epoch.clone(), revision, map.clone()),
        );
        script
            .deliveries
            .push((target.sandbox_id, key.to_owned(), delivery.mode));
        Ok(crate::subsystems::GuestEnvironment {
            epoch: held_epoch,
            revision,
            entries: map,
            reader_gid: delivery.reader_gid,
        })
    }

    fn application(
        &self,
        target: &GuestTarget,
        _bound: Duration,
    ) -> Result<crate::subsystems::GuestApplication, GuestError> {
        let script = self.script.lock();
        let (generation, phase) = script
            .applications
            .get(&target.sandbox_id)
            .cloned()
            .unwrap_or((1, "running".to_owned()));
        let (epoch, revision) = script
            .environments
            .get(&target.sandbox_id)
            .map_or((fake_epoch(target), 0), |(epoch, revision, _)| {
                (epoch.clone(), *revision)
            });
        let ended = (script.launched.iter().rev())
            .find(|(sandbox, _)| *sandbox == target.sandbox_id)
            .and_then(|(_, argv)| script.ends_at_once.get(argv.first()?))
            .cloned();
        let phase = ended.as_ref().map_or(phase, |_| "failed".to_owned());
        let (failure, last_output) = ended.unzip();
        Ok(crate::subsystems::GuestApplication {
            generation,
            phase,
            environment_epoch: epoch,
            environment_revision: revision,
            failure,
            last_output,
        })
    }

    fn start_application(
        &self,
        target: &GuestTarget,
        _key: &str,
        request: &agentrun_guest_wire::operations::StartApplicationRequest,
        _bound: Duration,
    ) -> Result<crate::subsystems::GuestApplication, GuestError> {
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        self.host.journal.push("guest: launch");
        let mut script = self.script.lock();
        script
            .launched
            .push((target.sandbox_id, request.command.argv.clone()));
        let held = script
            .environments
            .get(&target.sandbox_id)
            .map(|(_, _, map)| map.clone())
            .unwrap_or_default();
        script.launch_environments.push((target.sandbox_id, held));
        let mounted = script.mounted.len();
        script.mounted_at_launch.push((target.sandbox_id, mounted));
        let toolkits = script.toolkits.len();
        script
            .toolkits_at_launch
            .push((target.sandbox_id, toolkits));
        script
            .applications
            .insert(target.sandbox_id, (1, "running".to_owned()));
        let (epoch, revision) = script
            .environments
            .get(&target.sandbox_id)
            .map(|(epoch, revision, _)| (epoch.clone(), *revision))
            .unwrap_or_else(|| (fake_epoch(target), 0));
        Ok(crate::subsystems::GuestApplication {
            generation: 1,
            phase: "running".to_owned(),
            environment_epoch: epoch,
            environment_revision: revision,
            failure: None,
            last_output: None,
        })
    }

    fn probe_application(
        &self,
        target: &GuestTarget,
        _application: &agentrun_guest_wire::operations::StartApplicationRequest,
        _bound: Duration,
    ) -> Result<bool, GuestError> {
        let mut script = self.script.lock();
        script.probes += 1;
        if script.unready_probes > 0 {
            script.unready_probes -= 1;
            return Ok(false);
        }
        let argv0 = script
            .launched
            .iter()
            .rev()
            .find(|(sandbox, _)| *sandbox == target.sandbox_id)
            .and_then(|(_, argv)| argv.first().cloned())
            .unwrap_or_default();
        Ok(!script.never_ready.contains(&argv0) && !script.ends_at_once.contains_key(&argv0))
    }

    fn replace_application(
        &self,
        target: &GuestTarget,
        key: &str,
        restart: &crate::subsystems::ApplicationRestart,
        _deadline: Instant,
    ) -> Result<crate::subsystems::GuestApplication, GuestError> {
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        if let Some(outcome) = self.script.lock().replacements.get(key) {
            return Ok(outcome.clone());
        }
        let current = self.application(target, Duration::ZERO)?;
        let mut script = self.script.lock();
        if restart.expected_epoch != current.environment_epoch
            || restart.expected_revision != current.environment_revision
            || restart
                .expected_generation
                .is_some_and(|generation| generation != current.generation)
        {
            return Err(GuestError::Refused {
                reason: "a restart of another version".into(),
            });
        }
        let generation = current.generation + 1;
        let phase = if script.fail_readiness.contains(&target.sandbox_id) {
            "failed"
        } else {
            "ready"
        };
        script
            .applications
            .insert(target.sandbox_id, (generation, phase.to_owned()));
        let environment = script
            .environments
            .get(&target.sandbox_id)
            .map(|(_, _, map)| map.clone())
            .unwrap_or_default();
        script
            .restarts
            .push((target.sandbox_id, key.to_owned(), environment));
        let outcome = crate::subsystems::GuestApplication {
            generation,
            phase: phase.to_owned(),
            environment_epoch: current.environment_epoch,
            environment_revision: current.environment_revision,
            failure: (phase == "failed").then(|| "the readiness check failed".to_owned()),
            last_output: None,
        };
        script.replacements.insert(key.to_owned(), outcome.clone());
        if script.lose_replacements > 0 {
            script.lose_replacements -= 1;
            return Err(GuestError::Unanswered {
                reason: "the script loses the answer".into(),
            });
        }
        Ok(outcome)
    }

    fn set_hooks(
        &self,
        target: &GuestTarget,
        key: &str,
        hooks: &agentrun_guest_wire::operations::SetHooksRequest,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        self.script
            .lock()
            .hooks_set
            .push((target.sandbox_id, key.to_owned(), hooks.clone()));
        Ok(())
    }

    fn set_memory_guard(
        &self,
        target: &GuestTarget,
        early_kill: bool,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        self.host.journal.push("guest: memory guard");
        self.script
            .lock()
            .guards
            .push((target.sandbox_id, early_kill));
        Ok(())
    }

    fn tell_settings(
        &self,
        target: &GuestTarget,
        settings: crate::GuestSettings,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        let mut script = self.script.lock();
        if script.refuses_settings {
            return Err(GuestError::Unsupported {
                reason: "the kernel reclaims from no cgroup".to_owned(),
            });
        }
        script.told.push((target.sandbox_id, settings));
        Ok(())
    }

    fn sentry_dumps(
        &self,
        target: &GuestTarget,
        containers: Option<Vec<String>>,
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::SentryDiagnostics>, GuestError> {
        use agentrun_guest_wire::operations::{SentryDiagnostics, SentryHealth, SentryLauncher};
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        let sentry = |launcher, container: Option<String>| SentryDiagnostics {
            launcher,
            container,
            log: "{\"line\":1}\n".to_owned(),
            log_dropped_bytes: 0,
            metrics: Vec::new(),
            health: SentryHealth {
                timeout_ms: 1_000,
                table_busy: false,
                stuck: Vec::new(),
                async_stuck_ms: None,
            },
            dump: Some("goroutine 1".to_owned()),
            error: None,
        };
        Ok(match containers {
            Some(names) => names
                .into_iter()
                .map(|name| sentry(SentryLauncher::Oci, Some(name)))
                .collect(),
            None => vec![sentry(SentryLauncher::Agent, None)],
        })
    }

    fn diagnostics(
        &self,
        target: &GuestTarget,
        request: &agentrun_guest_wire::operations::GetDiagnosticsRequest,
        _bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::GetDiagnosticsResponse, GuestError> {
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        let mut script = self.script.lock();
        script.drains.push((target.sandbox_id, request.ack_offer));
        // One new sample a drain; what the last confirmed offer named is not offered again.
        let asked = script
            .drains
            .iter()
            .filter(|(sandbox, _)| *sandbox == target.sandbox_id)
            .count() as u64;
        let confirmed = request.ack_offer.unwrap_or(0);
        Ok(agentrun_guest_wire::operations::GetDiagnosticsResponse {
            samples: (confirmed + 1..=asked).map(fake_sample).collect(),
            overwritten: 0,
            offer: asked,
            sentries: None,
        })
    }

    fn metrics(
        &self,
        target: &GuestTarget,
        _bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::MetricsResponse, GuestError> {
        if !self.host.answers(target.backend_id) {
            return Err(GuestError::Unanswered {
                reason: "the guest is silent".into(),
            });
        }
        Ok(agentrun_guest_wire::operations::MetricsResponse {
            load1_milli: 0,
            mem_available_bytes: 1 << 20,
            mem_total_bytes: 2 << 20,
            memory_scope:
                agentrun_guest_wire::operations::MemoryMetricScope::GuestVisibleNotHostResident,
            process_count: 1,
            uptime_us: 1,
            oom_kills: 0,
            recent_oom_kills: Vec::new(),
            supervised: Vec::new(),
            hooks: None,
        })
    }

    fn open_envd(
        &self,
        target: &GuestTarget,
        _bound: Duration,
    ) -> Result<Box<dyn crate::subsystems::EnvdSession>, GuestError> {
        self.step(EnvdStep::Open);
        self.answers(target)?;
        self.daemons.lock().sessions += 1;
        Ok(Box::new(FakeEnvdSession {
            guest: self.clone(),
            target: target.clone(),
            execution: None,
        }))
    }

    fn initialize_envd(
        &self,
        target: &GuestTarget,
        _port: u16,
        body: &str,
        _bound: Duration,
    ) -> Result<crate::subsystems::HttpAnswer, GuestError> {
        self.answers(target)?;
        Ok(self.daemon_takes(target.sandbox_id, body))
    }

    fn envd_command(
        &self,
        target: &GuestTarget,
        port: u16,
        credential: &str,
        argv: &[&str],
        _bound: Duration,
    ) -> Result<crate::envd::CommandAnswer, GuestError> {
        self.answers(target)?;
        let mut script = self.script.lock();
        let argv = argv.iter().map(|arg| (*arg).to_owned()).collect();
        script
            .sdk_commands
            .push((target.sandbox_id, port, credential.to_owned(), argv));
        let end = script.sdk_command_end.clone();
        Ok(end.unwrap_or(crate::envd::CommandAnswer::Exited(0)))
    }

    fn envd_metrics(
        &self,
        target: &GuestTarget,
        port: u16,
        credential: &str,
        _bound: Duration,
    ) -> Result<crate::subsystems::HttpAnswer, GuestError> {
        let mut script = self.script.lock();
        script
            .envd_asked
            .push((target.sandbox_id, port, credential.to_owned()));
        let (status, excerpt) = script
            .envd_readings
            .get(&target.sandbox_id)
            .cloned()
            .ok_or_else(|| GuestError::Unanswered {
                reason: "the daemon is silent".into(),
            })?;
        Ok(crate::subsystems::HttpAnswer { status, excerpt })
    }
}

/// One export table addition: the admission's epoch and mark, and the entries.
pub type ExportsAdded = ((u64, u32), Vec<crate::subsystems::ExportTableEntry>);

/// The group the fake native network places every execution in.
pub const PLACED_IN: Uuid = Uuid::from_bytes([6; 16]);

/// The fake native network: what it was told to admit and retire, and what it serves now.
#[derive(Debug, Default)]
pub struct FakeNetwork {
    pub journal: Journal,
    /// Every admission queued, in order.
    pub admitted: Mutex<Vec<crate::subsystems::EgressAdmission>>,
    /// Every admission retired, by epoch and mark.
    pub retired: Mutex<Vec<(u64, u32)>>,
    /// The admissions served now, by epoch and mark.
    pub open: Mutex<BTreeMap<(u64, u32), crate::subsystems::EgressAdmission>>,
    /// The admissions that hold a place of a worker, by epoch and mark.
    pub places: Mutex<std::collections::BTreeSet<(u64, u32)>>,
    /// The sandboxes whose data plane is held.
    pub held: Mutex<std::collections::BTreeSet<SandboxId>>,
    /// Whether the plane carries live policy updates.
    pub transfers: std::sync::atomic::AtomicBool,
    /// Whether the node has no gateway for its guests.
    pub no_gateway: std::sync::atomic::AtomicBool,
    /// Every live update step run, in order.
    pub steps: Mutex<Vec<crate::subsystems::PolicyStep>>,
    /// Steps that fail; a commit listed in `lost` applies and answers a failure.
    pub fail_steps: Mutex<Vec<crate::subsystems::PolicyStep>>,
    /// How long the worker takes to prepare a transfer.
    pub prepares_for: Mutex<Duration>,
    /// Commits whose answer is lost after they applied.
    pub lost: std::sync::atomic::AtomicBool,
    /// Whether the evidence fails to read.
    pub unreadable: std::sync::atomic::AtomicBool,
    /// The kernel's evidence of each sandbox's binding.
    pub evidence: Mutex<BTreeMap<SandboxId, crate::subsystems::PolicyEvidence>>,
    /// The marks the kernel's gates hold open, by epoch and mark.
    pub gates: Mutex<std::collections::BTreeSet<(u64, u32)>>,
    /// Every export table addition: the admission's epoch and mark and the entries.
    pub exports_added: Mutex<Vec<ExportsAdded>>,
    /// Whether an export table addition is refused.
    pub refuse_exports: std::sync::atomic::AtomicBool,
    /// Whether the kernel refuses an admission's binding or gates.
    pub refuse_admit: std::sync::atomic::AtomicBool,
    /// Why no admission is served, while it is set.
    pub unserved: Mutex<Option<String>>,
    /// The guest whose mounts are counted at each wait for a served admission.
    pub watched: std::sync::OnceLock<Arc<FakeGuest>>,
    /// Every wait for a served admission: the sandbox, and the live and toolkit mounts any
    /// guest had been asked for by then.
    pub awaited: Mutex<Vec<(SandboxId, usize)>>,
    /// Whether a started VM's network is not handed over.
    pub refuse_hand_over: std::sync::atomic::AtomicBool,
    /// Whether the kernel refuses an admission's cut.
    pub refuse_cut: std::sync::atomic::AtomicBool,
    /// UDP sockets of the retiring epoch their holders keep: each fails the epoch's proof.
    pub held_sockets: std::sync::atomic::AtomicUsize,
    /// The epoch proofs taken.
    pub proofs: std::sync::atomic::AtomicUsize,
    /// Every pooled slot a run took: the sandbox, its run and the slot's token.
    pub pooled_takes: Mutex<Vec<(SandboxId, u64, u64)>>,
    /// Whether a run refuses a pooled process's slot (it holds one already).
    pub refuse_pooled: std::sync::atomic::AtomicBool,
    /// Every VMM launch told: the sandbox, its run and the VMM.
    pub launched: Mutex<Vec<(SandboxId, u64, BackendId)>>,
    /// Every VMM exit told: the sandbox, its run and the VMM.
    pub exited: Mutex<Vec<(SandboxId, u64, BackendId)>>,
    /// Every set of TAP queues taken back from an adopted VMM: the sandbox, its run and how many.
    pub taken_back: Mutex<Vec<(SandboxId, u64, usize)>>,
    /// Every binding made with no admission: the sandbox, its run and the policy digest.
    pub bound: Mutex<Vec<(SandboxId, u64, String)>>,
    /// Whether the kernel refuses a binding made with no admission.
    pub refuse_bind: std::sync::atomic::AtomicBool,
    /// What the worker counts for each served admission; none counts nothing.
    pub traffic: Mutex<Option<crate::subsystems::NetworkTraffic>>,
    /// Every word of a held run, in order: `held`, `runs on` or `ended`.
    pub held_runs: Mutex<Vec<(&'static str, SandboxId)>>,
    /// Whether each run holds a slot, which its admission's record then names.
    pub lends_slots: std::sync::atomic::AtomicBool,
    /// The last generation whose slot is gone; 0 where none is. The runs up to it are admitted
    /// no more.
    pub lost_slots: AtomicU64,
    /// The starts told of: begun and ended.
    pub starts: Mutex<(u64, u64)>,
    /// The NIC the node gives its guests; none for a node with no native network.
    pub guest: Mutex<Option<agentrun_vmm_ir::Nic>>,
}

impl FakeNetwork {
    /// The admissions served now of `sandbox`.
    pub fn open_of(&self, sandbox: SandboxId) -> Vec<crate::subsystems::EgressAdmission> {
        self.open
            .lock()
            .values()
            .filter(|admission| admission.sandbox == sandbox)
            .cloned()
            .collect()
    }
}

impl FakeGuest {
    /// The live and toolkit mounts the guests were asked for so far.
    pub fn mounts_asked(&self) -> usize {
        let script = self.script.lock();
        let again: usize = script.mounted_again.iter().map(|(_, live, _)| live).sum();
        script.mounted.len() + script.toolkits.len() + again
    }
}

/// The slot the fake network's run `generation` holds.
pub fn fake_slot(generation: u64) -> crate::subsystems::HeldSlot {
    crate::subsystems::HeldSlot {
        name: format!("slot-{generation}"),
        tap: format!("at0aa{generation:010x}"),
        zone: 7,
        subnet: 3,
        plan: "plan".to_owned(),
    }
}

impl crate::subsystems::NetworkPlane for FakeNetwork {
    fn native_guest(&self) -> Option<crate::subsystems::NativeGuest> {
        let nic = self.guest.lock().clone()?;
        let network = agentrun_vmm_driver::GuestNetwork {
            mtu: nic.link.map_or(1500, |link| link.mtu),
            gateway_mac: [2, 0, 0, 0, 0, 1],
            ipv4: None,
            ipv6: None,
            dns: None,
        };
        Some(crate::subsystems::NativeGuest { nic, network })
    }

    fn held_slot(
        &self,
        _sandbox: SandboxId,
        generation: u64,
    ) -> Option<crate::subsystems::HeldSlot> {
        self.lends_slots
            .load(Ordering::SeqCst)
            .then(|| fake_slot(generation))
    }

    fn lost_slot(&self, _sandbox: SandboxId, generation: u64) -> bool {
        generation <= self.lost_slots.load(Ordering::SeqCst)
    }

    fn hold_run(&self, sandbox: SandboxId) {
        self.held_runs.lock().push(("held", sandbox));
    }

    fn held_runs_on(&self, sandbox: SandboxId) {
        self.held_runs.lock().push(("runs on", sandbox));
    }

    fn held_ended(&self, sandbox: SandboxId) {
        self.held_runs.lock().push(("ended", sandbox));
    }

    fn usage(
        &self,
        admission: &crate::subsystems::EgressAdmission,
        _deadline: Instant,
    ) -> Option<crate::subsystems::NetworkTraffic> {
        self.open
            .lock()
            .contains_key(&(admission.epoch, admission.mark))
            .then(|| *self.traffic.lock())
            .flatten()
    }

    fn gateway(&self) -> Option<std::net::IpAddr> {
        let is_there = !self.no_gateway.load(Ordering::SeqCst);
        is_there.then(|| std::net::IpAddr::from([169, 254, 0, 1]))
    }

    fn start_began(&self) {
        self.starts.lock().0 += 1;
    }

    fn start_ended(&self) {
        self.starts.lock().1 += 1;
    }

    fn take_pooled(&self, sandbox: SandboxId, generation: u64, token: u64) -> bool {
        if self.refuse_pooled.load(Ordering::SeqCst) {
            return false;
        }
        self.pooled_takes.lock().push((sandbox, generation, token));
        true
    }

    fn add_exports(
        &self,
        admission: &crate::subsystems::EgressAdmission,
        entries: &[crate::subsystems::ExportTableEntry],
        _deadline: Instant,
    ) -> Result<(), String> {
        if self.refuse_exports.load(Ordering::SeqCst) {
            return Err("the worker refused the entries".to_owned());
        }
        if !self
            .open
            .lock()
            .contains_key(&(admission.epoch, admission.mark))
        {
            return Err("the admission is not served".to_owned());
        }
        self.exports_added
            .lock()
            .push(((admission.epoch, admission.mark), entries.to_vec()));
        Ok(())
    }

    fn await_served(
        &self,
        admission: &crate::subsystems::EgressAdmission,
        _deadline: Instant,
    ) -> Result<(), String> {
        self.journal.push("network: served");
        let asked = self.watched.get().map_or(0, |guest| guest.mounts_asked());
        self.awaited.lock().push((admission.sandbox, asked));
        match self.unserved.lock().clone() {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    fn hand_over(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        if self.refuse_hand_over.load(Ordering::SeqCst) {
            return Err(host_failure("the link is gone"));
        }
        self.held.lock().remove(&sandbox);
        Ok(())
    }

    fn close_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.journal.push("network: close");
        self.held.lock().insert(sandbox);
        Ok(())
    }

    fn open_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.journal.push("network: open");
        self.held.lock().remove(&sandbox);
        Ok(())
    }

    fn hold_sessions(&self, _sandbox: SandboxId) {
        self.journal.push("network: hold sessions");
    }

    fn let_sessions(&self, _sandbox: SandboxId) {
        self.journal.push("network: let sessions");
    }

    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.held.lock().remove(&sandbox);
        Ok(())
    }

    fn vmm_launched(&self, sandbox: SandboxId, generation: u64, backend: BackendId) {
        self.launched.lock().push((sandbox, generation, backend));
    }

    fn vmm_exited(&self, sandbox: SandboxId, generation: u64, backend: BackendId) {
        self.exited.lock().push((sandbox, generation, backend));
    }

    fn take_back_queues(
        &self,
        sandbox: SandboxId,
        generation: u64,
        queues: Vec<std::os::fd::OwnedFd>,
    ) {
        self.taken_back
            .lock()
            .push((sandbox, generation, queues.len()));
    }

    fn bind(
        &self,
        sandbox: SandboxId,
        generation: u64,
        policy_digest: &str,
    ) -> Result<(), BoxError> {
        if self.refuse_bind.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the kernel refused the binding",
            )));
        }
        self.bound
            .lock()
            .push((sandbox, generation, policy_digest.to_owned()));
        Ok(())
    }

    fn admit(&self, admission: &crate::subsystems::EgressAdmission) -> Result<(), BoxError> {
        if self.refuse_admit.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the kernel refused the binding",
            )));
        }
        if self.lost_slot(admission.sandbox, admission.generation) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the run holds no slot",
            )));
        }
        self.journal.push("network: admit");
        self.admitted.lock().push(admission.clone());
        self.open
            .lock()
            .insert((admission.epoch, admission.mark), admission.clone());
        self.gates.lock().insert((admission.epoch, admission.mark));
        Ok(())
    }

    fn prove_epoch_retired(
        &self,
        _range: agentrun_net::MarkRange,
    ) -> Result<agentrun_net::EpochProof, BoxError> {
        self.proofs.fetch_add(1, Ordering::SeqCst);
        let held = agentrun_net::SockEntry {
            family: agentrun_network_policy::Family::V4,
            protocol: agentrun_net::IPPROTO_UDP,
            state: 7,
            local: std::net::IpAddr::from([169, 254, 0, 21]),
            local_port: 5_353,
            remote: std::net::IpAddr::from([192, 0, 2, 9]),
            remote_port: 53,
            id: [0; 48],
        };
        Ok(agentrun_net::EpochProof {
            host: agentrun_net::Leftover::default(),
            hub: agentrun_net::Leftover {
                destroyed: 0,
                left: vec![held; self.held_sockets.load(Ordering::SeqCst)],
            },
        })
    }

    fn assign(
        &self,
        admission: &crate::subsystems::EgressAdmission,
    ) -> Result<Option<Uuid>, String> {
        self.places.lock().insert((admission.epoch, admission.mark));
        Ok(Some(PLACED_IN))
    }

    fn unassign(&self, admission: &crate::subsystems::EgressAdmission) {
        self.places
            .lock()
            .remove(&(admission.epoch, admission.mark));
    }

    fn retire(&self, _sandbox: SandboxId, epoch: u64, mark: u32) -> Result<(), BoxError> {
        if self.refuse_cut.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the kernel refused the cut",
            )));
        }
        self.journal.push("network: retire");
        self.retired.lock().push((epoch, mark));
        self.places.lock().remove(&(epoch, mark));
        self.open.lock().remove(&(epoch, mark));
        self.gates.lock().remove(&(epoch, mark));
        Ok(())
    }

    fn transfers_policy(&self) -> bool {
        self.transfers.load(std::sync::atomic::Ordering::Acquire)
    }

    fn policy_step(
        &self,
        sandbox: SandboxId,
        transfer: &crate::subsystems::PolicyTransfer,
        step: crate::subsystems::PolicyStep,
    ) -> Result<(), BoxError> {
        use crate::subsystems::{PolicyEvidence, PolicyStep};
        self.steps.lock().push(step);
        let lost =
            step == PolicyStep::Commit && self.lost.load(std::sync::atomic::Ordering::Acquire);
        if !lost && self.fail_steps.lock().contains(&step) {
            return Err(BoxError::new(crate::error::EngineError::invalid(format!(
                "the fake network fails {step:?}"
            ))));
        }
        let evidence =
            |admission: &crate::subsystems::EgressAdmission, revision, phase| PolicyEvidence {
                operation: transfer.operation,
                fence: transfer.fence,
                revision,
                mark: admission.mark,
                phase,
                digest: admission.policy_digest.clone(),
            };
        let previous = (transfer.previous.epoch, transfer.previous.mark);
        let next = (transfer.next.epoch, transfer.next.mark);
        match step {
            PolicyStep::Stage => {
                self.evidence
                    .lock()
                    .insert(sandbox, evidence(&transfer.next, transfer.revision, 's'));
            }
            PolicyStep::Commit => {
                let mut gates = self.gates.lock();
                gates.remove(&previous);
                gates.insert(next);
                drop(gates);
                let mut open = self.open.lock();
                open.remove(&previous);
                open.insert(next, transfer.next.clone());
                drop(open);
                self.evidence
                    .lock()
                    .insert(sandbox, evidence(&transfer.next, transfer.revision, 'a'));
                if lost {
                    return Err(BoxError::new(crate::error::EngineError::invalid(
                        "the commit's answer was lost",
                    )));
                }
            }
            PolicyStep::Abandon => {
                self.gates.lock().remove(&next);
                self.open.lock().remove(&next);
                self.evidence.lock().insert(
                    sandbox,
                    evidence(&transfer.previous, transfer.previous_revision, 'a'),
                );
            }
            PolicyStep::Close => {
                let mut gates = self.gates.lock();
                gates.remove(&previous);
                gates.remove(&next);
                drop(gates);
                let mut open = self.open.lock();
                open.remove(&previous);
                open.remove(&next);
                drop(open);
                self.evidence
                    .lock()
                    .insert(sandbox, evidence(&transfer.next, transfer.revision, 'c'));
            }
            PolicyStep::Prepare => std::thread::sleep(*self.prepares_for.lock()),
            PolicyStep::Publish => {}
        }
        Ok(())
    }

    fn policy_evidence(
        &self,
        sandbox: SandboxId,
    ) -> Result<Option<crate::subsystems::PolicyEvidence>, BoxError> {
        if self.unreadable.load(std::sync::atomic::Ordering::Acquire) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the evidence does not read",
            )));
        }
        Ok(self.evidence.lock().get(&sandbox).cloned())
    }
}

/// The fake assembly: the test VM description; a restore maps the fake checkpoint's memory.
#[derive(Debug)]
pub struct FakeAssembly {
    pub dir: PathBuf,
    pub hooks: TemplateHooks,
    pub released: Mutex<Vec<(SandboxId, BackendId)>>,
    /// Every run told that its held VM runs again.
    pub ran_again: Mutex<Vec<(SandboxId, ExecutionGeneration)>>,
    /// The kills that wait for a sandbox's lock.
    pub hurries: Mutex<Vec<SandboxId>>,
    /// A seal goes on until a kill waits for it.
    pub seals_until_hurried: std::sync::atomic::AtomicBool,
    /// Every published disk laid out: its closure and its drive.
    pub published: Mutex<Vec<(PathBuf, u32)>>,
    /// The templates pulled, held beside the test template.
    pub pulled: Mutex<Vec<(ResolvedTemplate, Option<PathBuf>)>>,
}

impl StartAssembly for FakeAssembly {
    fn resolve_template(&self, reference: &str) -> Result<ResolvedTemplate, BoxError> {
        if let Some((pulled, _)) = self
            .pulled
            .lock()
            .iter()
            .rev()
            .find(|(template, _)| template.reference == reference)
        {
            return Ok(pulled.clone());
        }
        if reference != TEMPLATE {
            return Err(BoxError::new(crate::EngineError::invalid(
                "no such template",
            )));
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
        memory: crate::flat::PlannedMemory<'_>,
    ) -> Result<LaidOutRestore, BoxError> {
        Ok(LaidOutRestore {
            spec: saved.spec().clone(),
            memory: RestoreMemory {
                // The flat memory image the plan leased, else the checkpoint's own file.
                image: memory.image.map_or_else(
                    || checkpoint.join(MEMORY_FILE),
                    |mapped| mapped.image.clone(),
                ),
                lineage: Vec::new(),
            },
            mode: RestoreMode::Mmap,
        })
    }

    fn hurry(&self, sandbox: SandboxId) {
        self.hurries.lock().push(sandbox);
    }

    fn hurried(&self, sandbox: SandboxId) {
        let mut hurries = self.hurries.lock();
        let at = hurries.iter().position(|waits| *waits == sandbox);
        hurries.remove(at.expect("a hurry began"));
    }

    fn seal(
        &self,
        sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<serde_json::Value>, BoxError> {
        while self.seals_until_hurried.load(Ordering::SeqCst)
            && !self.hurries.lock().contains(&sandbox)
        {
            std::thread::yield_now();
        }
        // It keeps no chain: the disks lie in the checkpoint as they are.
        let hold = capture.dir.file_name().unwrap_or_default();
        let held = crate::subsystems::HeldChains {
            hold: hold.to_string_lossy().into_owned(),
            drives: Vec::new(),
            memory: None,
        };
        Ok(Some(serde_json::to_value(held).unwrap()))
    }

    fn ran_again(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        self.ran_again.lock().push((sandbox, generation));
        Ok(())
    }

    fn release(&self, sandbox: SandboxId, backend_id: BackendId) -> Result<(), BoxError> {
        self.released.lock().push((sandbox, backend_id));
        Ok(())
    }

    fn install_pulled(
        &self,
        template: &ResolvedTemplate,
        disk_base: Option<&Path>,
        _chains: Option<crate::subsystems::TemplateHead>,
    ) -> Result<(), BoxError> {
        self.pulled
            .lock()
            .push((template.clone(), disk_base.map(Path::to_path_buf)));
        Ok(())
    }

    fn lay_out_published(
        &self,
        checkpoint: &Path,
        disk: &crate::subsystems::PublishedDisk,
        _staged: Option<crate::subsystems::StagedDelta>,
    ) -> Result<(), BoxError> {
        for layer in &disk.layers {
            assert!(layer.is_file(), "a layer is a local file");
        }
        self.published
            .lock()
            .push((checkpoint.to_path_buf(), disk.drive));
        Ok(())
    }
}

/// The tenant of every test sandbox.
pub fn tenant() -> TenantId {
    TenantId::from_value(1_234_567).unwrap()
}

/// Another tenant: the owner of templates that the test tenant may start from.
pub fn other_tenant() -> TenantId {
    TenantId::from_value(7_654_321).unwrap()
}

/// A new sandbox ID of the test tenant.
pub fn sandbox() -> SandboxId {
    SandboxId::from_uuid(tenant(), Uuid::now_v7(), NodeTag::from_value(42).unwrap())
}

/// Runs `work`, which ends where it stands, as the work of a killed process does, at the first
/// kill point that `at` answers `true` for.
pub(crate) fn crash_when(
    mut at: impl FnMut(crate::kp::Point) -> bool + 'static,
    work: impl FnOnce(),
) {
    use crate::kp::{Crash, hook};
    hook::arm(move |point, _| at(point));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    hook::disarm();
    let payload = outcome.expect_err("the work reached no such point");
    assert!(payload.downcast_ref::<Crash>().is_some());
}

/// A mutation under a new operation.
pub fn mutation() -> Mutation {
    let operation = OperationId::from_uuid(Uuid::now_v7());
    Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(operation.to_string().as_bytes()),
        run: None,
    }
}

/// The ceiling of a test node.
pub fn ceiling() -> Charge {
    Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 64)
}

/// A node over the fake host.
pub struct FakeNode {
    pub dir: tempfile::TempDir,
    pub host: FakeHost,
    pub clock: ManualClock,
    pub guest: Arc<FakeGuest>,
    pub assembly: Arc<FakeAssembly>,
    pub identity: StoreIdentity,
    pub settings: EngineSettings,
    pub engine: Option<Engine<FakeDriver>>,
    /// The node's own assembly over local chains, where the node runs it in place of the fake.
    pub local: Option<Arc<crate::subsystems::LocalAssembly>>,
    /// The fake durable origin the node fetches from.
    pub remote: Arc<FakeRemote>,
    /// The fake remote process's publication steps.
    pub publisher: Arc<FakePublisher>,
    /// The fake native network.
    pub network: Arc<FakeNetwork>,
    /// The fake control store's archive calls.
    pub archives: Arc<FakeArchives>,
    /// The cell and the origin of the versions that are to be durable, where the node has them.
    pub far: Option<Arc<crate::versions::testing::Far>>,
    /// The cell that is told of the disk versions, where the node has one.
    pub lists: Option<Arc<crate::versions::testing::ListsCell>>,
    /// The mount plane, where the node runs one.
    pub mounts: Option<Arc<dyn crate::subsystems::MountPlane>>,
    /// The network process's session activity, where a test sets one before a restart.
    pub sessions: Option<Arc<dyn crate::subsystems::SessionActivity>>,
    /// The fake remote process's backings, where the node's assembly serves closures.
    pub backings: Arc<FakeBackings>,
    /// The fake measurement of the node's filesystems: none measured until a test sets one.
    pub disk: Arc<FakeDisk>,
    /// The node's CPU template catalog, where a test sets one.
    pub cpu_catalog: Option<CpuTemplateCatalog>,
    /// The catalog of the tenants' network policies, empty until a test tells it of one.
    pub policies: crate::policies::PolicyCatalog,
}

/// One reading every filesystem gives, where a test set it, and the readings of the
/// filesystems of given directories (the longest one holding a measured path wins).
#[derive(Debug, Default)]
pub struct FakeDisk(
    pub Mutex<Option<crate::flat::DiskReading>>,
    pub Mutex<Vec<(PathBuf, crate::flat::DiskReading)>>,
);

impl FakeDisk {
    /// Every filesystem reads `size` bytes with `available` of them available.
    pub fn set(&self, size: u64, available: u64) {
        *self.0.lock() = Some(crate::flat::DiskReading { size, available });
    }

    /// The filesystem of `dir` reads `used` of 1,000,000 MiB.
    pub fn set_at(&self, dir: &std::path::Path, used: u64) {
        let reading = crate::flat::DiskReading {
            size: 1_000_000 << 20,
            available: (1_000_000 - used.min(1_000_000)) << 20,
        };
        let mut at = self.1.lock();
        at.retain(|(of, _)| of != dir);
        at.push((dir.to_path_buf(), reading));
    }
}

impl crate::flat::DiskMeter for FakeDisk {
    fn measure(&self, dir: &std::path::Path) -> Option<crate::flat::DiskReading> {
        let at = self.1.lock();
        at.iter()
            .filter(|(of, _)| dir.starts_with(of))
            .max_by_key(|(of, _)| of.as_os_str().len())
            .map(|(_, reading)| *reading)
            .or(*self.0.lock())
    }
}

/// One backing a fake serves: whether it ended.
#[derive(Debug)]
pub struct FakeHold(pub Arc<std::sync::atomic::AtomicBool>);

impl crate::subsystems::BackingHold for FakeHold {
    fn ended(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn expect_vmm(&self, _vmm: crate::subsystems::ExpectedVmm) -> Result<(), BoxError> {
        Ok(())
    }
}

/// A backing that a pager serves: its socket is there once it is told of its VMM, which it is
/// armed for then.
#[derive(Debug)]
struct FakePager {
    socket: PathBuf,
    vmm: Mutex<Option<i32>>,
    ended: Arc<std::sync::atomic::AtomicBool>,
}

impl crate::subsystems::BackingHold for FakePager {
    fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    fn expect_vmm(&self, vmm: crate::subsystems::ExpectedVmm) -> Result<(), BoxError> {
        assert!(self.vmm.lock().replace(vmm.pid).is_none(), "told once");
        fs::write(&self.socket, b"").unwrap();
        Ok(())
    }

    fn armed_for(&self) -> Result<Option<i32>, BoxError> {
        Ok(*self.vmm.lock())
    }
}

/// The fake remote process's backings: each device a file under a directory, every call
/// recorded.
#[derive(Debug, Default)]
pub struct FakeBackings {
    /// Where the devices are.
    pub dir: PathBuf,
    /// Every memory backing opened.
    pub memory: Mutex<Vec<agentrun_node_channel::records::backing::MemoryBackingSpec>>,
    /// Every root backing opened.
    pub roots: Mutex<Vec<agentrun_node_channel::records::backing::RootfsBackingSpec>>,
    /// Every close: the kind, the execution and the backing.
    pub closed: Mutex<Vec<(crate::subsystems::BackingKind, u64, Option<u64>)>>,
    /// Closes are refused while this is set; each is noted all the same.
    pub refuse_closes: std::sync::atomic::AtomicBool,
    /// Every backing ends once this is set.
    pub ended: Arc<std::sync::atomic::AtomicBool>,
    /// The next opens are refused.
    pub refuse: std::sync::atomic::AtomicBool,
    pub next: AtomicU64,
    /// The read record every root device publishes, where a test set one.
    pub root_reads: Mutex<Option<agentrun_node_channel::records::backing::DiskReadRecord>>,
    /// Every flush of a root device's record: the sandbox and the execution.
    pub root_flushes: Mutex<Vec<(SandboxId, u64)>>,
    /// The read record each lower image's device publishes, where a test set one.
    pub lower_reads: Mutex<Vec<Option<agentrun_node_channel::records::backing::DiskReadRecord>>>,
    /// The store a part's device reads its chain's objects from.
    pub objects: PathBuf,
    /// The read record every memory device publishes, where a test set one.
    pub memory_record: Mutex<Option<agentrun_node_channel::records::backing::MemoryReadRecord>>,
    /// Every flush of a memory device's record: the sandbox and the execution.
    pub memory_flushes: Mutex<Vec<(SandboxId, u64)>>,
    /// Whether a memory device's flush fails.
    pub fail_memory_flush: std::sync::atomic::AtomicBool,
    /// Why the backings are withdrawn, where a test withdraws them.
    pub withdrawn: Mutex<Option<String>>,
    /// The opens in the order they were sent and answered.
    pub events: Mutex<Vec<&'static str>>,
    /// The next root opens are refused, the memory opens not.
    pub refuse_roots: std::sync::atomic::AtomicBool,
    /// It pages guests' memory where an open asks for no device.
    pub pages: std::sync::atomic::AtomicBool,
    /// It presents no device.
    pub no_devices: std::sync::atomic::AtomicBool,
    /// The pages that each paged guest gave back.
    pub given_back: Mutex<Vec<u64>>,
}

/// A memory open the fake was sent, answered at the wait.
#[derive(Debug)]
struct FakePending<'a> {
    backings: &'a FakeBackings,
    spec: agentrun_node_channel::records::backing::MemoryBackingSpec,
}

impl crate::subsystems::PendingMemory for FakePending<'_> {
    fn wait(self: Box<Self>) -> Result<crate::subsystems::ServedMemory, BoxError> {
        let FakePending { backings, spec } = *self;
        let served = crate::subsystems::ServedBackings::open_memory(backings, spec);
        backings.events.lock().push("memory answered");
        served
    }
}

impl FakeBackings {
    fn device(&self) -> Result<(u64, PathBuf), BoxError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "an open".to_owned(),
                reason: "the remote process is recovering".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        let backing = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let node = self.dir.join(format!("ublkb{backing}"));
        fs::write(&node, b"").unwrap();
        Ok((backing, node))
    }
}

impl crate::subsystems::ServedBackings for FakeBackings {
    fn serves(&self) -> bool {
        !self.no_devices.load(Ordering::SeqCst)
    }

    fn pages(&self) -> bool {
        self.pages.load(Ordering::SeqCst)
    }

    fn given_back(
        &self,
        _sandbox: SandboxId,
        _execution: u64,
        pages: u64,
    ) -> Result<agentrun_artifact_format::GenerationBitmap, BoxError> {
        let mut given = agentrun_artifact_format::GenerationBitmap::new(pages);
        (self.given_back.lock().iter()).for_each(|page| given.set(*page));
        Ok(given)
    }

    fn withdrawn(&self) -> Option<String> {
        self.withdrawn.lock().clone()
    }

    fn send_memory<'a>(
        &'a self,
        spec: agentrun_node_channel::records::backing::MemoryBackingSpec,
    ) -> Result<Box<dyn crate::subsystems::PendingMemory + 'a>, BoxError> {
        self.events.lock().push("memory sent");
        Ok(Box::new(FakePending {
            backings: self,
            spec,
        }))
    }

    fn open_root(
        &self,
        spec: agentrun_node_channel::records::backing::RootfsBackingSpec,
    ) -> Result<crate::subsystems::ServedRoot, BoxError> {
        self.events.lock().push("root opened");
        if self.refuse_roots.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a root backing's open".to_owned(),
                reason: "the device did not start".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        let (backing, node) = self.device()?;
        let size = agentrun_artifact_format::DiskChainDocument::decode(spec.manifest.as_bytes())
            .map(|document| document.virtual_size)
            .unwrap_or(1 << 20);
        // Each lower image's device, a file of its own.
        let lowers = (0..spec.lowers.len())
            .map(|index| {
                let lower = self.dir.join(format!("ublkb{backing}-lower{index}"));
                fs::write(&lower, b"").unwrap();
                lower
            })
            .collect();
        self.roots.lock().push(spec);
        Ok(crate::subsystems::ServedRoot {
            backing,
            node,
            device: crate::subsystems::DeviceIncarnation {
                device_number: 0x1_0000 + backing,
                size,
                disk_sequence: 7,
            },
            lowers,
            hold: Box::new(FakeHold(Arc::clone(&self.ended))),
        })
    }

    fn open_memory(
        &self,
        spec: agentrun_node_channel::records::backing::MemoryBackingSpec,
    ) -> Result<crate::subsystems::ServedMemory, BoxError> {
        let (backing, node) = self.device()?;
        if spec.device.is_none() {
            fs::remove_file(&node).unwrap();
            self.memory.lock().push(spec);
            return Ok(crate::subsystems::ServedMemory {
                backing,
                node: node.clone(),
                paged: true,
                descriptor: None,
                base: None,
                hold: Box::new(FakePager {
                    socket: node,
                    vmm: Mutex::new(None),
                    ended: Arc::clone(&self.ended),
                }),
            });
        }
        let device = spec.device.clone();
        let part = device.as_ref().and_then(|device| device.part.clone());
        let mut descriptor = None;
        let mut base = None;
        if let Some(part) = &part {
            let path = self.dir.join(format!("part-{backing}.m.cow"));
            present_part(&self.objects, &spec.manifest, part, &path, &node);
            descriptor = Some(path);
            if device.as_ref().is_some_and(|device| device.base.is_none()) {
                base = Some(self.device()?.1);
            }
        }
        self.memory.lock().push(spec);
        Ok(crate::subsystems::ServedMemory {
            backing,
            node,
            paged: false,
            descriptor,
            base,
            hold: Box::new(FakeHold(Arc::clone(&self.ended))),
        })
    }

    fn close(
        &self,
        kind: crate::subsystems::BackingKind,
        _sandbox: SandboxId,
        execution: u64,
        backing: Option<u64>,
    ) -> Result<(), BoxError> {
        self.closed.lock().push((kind, execution, backing));
        if self.refuse_closes.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::invalid("refused")));
        }
        Ok(())
    }

    fn has_ended(
        &self,
        _kind: crate::subsystems::BackingKind,
        _sandbox: SandboxId,
        _execution: u64,
    ) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    fn disk_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<agentrun_node_channel::records::backing::DiskReadRecord>, BoxError> {
        self.root_flushes.lock().push((sandbox, execution));
        Ok(self.root_reads.lock().clone())
    }

    fn memory_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<agentrun_node_channel::records::backing::MemoryReadRecord>, BoxError> {
        self.memory_flushes.lock().push((sandbox, execution));
        if self.fail_memory_flush.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a memory record's flush".to_owned(),
                reason: "the remote process did not answer".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        Ok(self.memory_record.lock().clone())
    }

    fn lower_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
        lowers: usize,
    ) -> Result<Vec<Option<agentrun_node_channel::records::backing::DiskReadRecord>>, BoxError>
    {
        self.root_flushes.lock().push((sandbox, execution));
        let mut reads = self.lower_reads.lock().clone();
        reads.resize(lowers, None);
        Ok(reads)
    }
}

/// The canonical text of an image's chain of one layer named by `seed`.
pub fn image_chain(seed: &[u8]) -> String {
    image_chain_of(seed, agentrun_artifact_format::RootRole::Disk)
}

/// [`image_chain`] of the role `root`.
pub fn image_chain_of(seed: &[u8], root: agentrun_artifact_format::RootRole) -> String {
    use agentrun_artifact_format::{
        BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName,
    };
    let layer = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".into(),
        name: ObjectName::Content(agentrun_identity::ObjectDigest::of_bytes(seed)),
        encoded_size: 1 << 22,
        payload: Extent {
            offset: 512,
            length: (1 << 22) - 1024,
        },
        layer_size: 1 << 30,
        index: Extent {
            offset: 4096,
            length: 16 * 256,
        },
        index_entries: 256,
    };
    let bytes = DiskChainDocument {
        minimum_reader_major: 2,
        subject: agentrun_identity::ObjectDigest::of_bytes(seed),
        logical_block_size: 4096,
        virtual_size: 1 << 30,
        // An overlay's images are EROFS; the metadata image has a device of each layer.
        filesystem: match &root {
            agentrun_artifact_format::RootRole::OverlayMetadata { layers } => {
                FilesystemProfile::Erofs {
                    block_size: 4096,
                    inline_data: false,
                    incompat_features: 0,
                    extra_devices: u16::try_from(layers.len()).unwrap(),
                }
            }
            _ => FilesystemProfile::Ext4 {
                block_size: 4096,
                incompat_features: 0x2c2,
                ro_compat_features: 0x46b,
            },
        },
        root,
        bootstrap: vec![BootstrapExtent {
            object: layer.name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        lowers: vec![layer],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: "test".into(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap()
    .bytes()
    .to_vec();
    String::from_utf8(bytes).unwrap()
}

/// Presents `part` of the memory chain `manifest` as the remote process does: its descriptor at
/// `descriptor` (the part's map, read from the generations' bitmaps in `objects`) and its packed
/// pages in the device file `node`, each data page read from its generation's raw data.
fn present_part(
    objects: &Path,
    manifest: &str,
    part: &agentrun_node_channel::records::backing::DevicePart,
    descriptor: &Path,
    node: &Path,
) {
    use agentrun_artifact_format::{
        GenerationBitmap, GenerationData, MemoryChainDocument, PAGE_SIZE,
    };
    use std::os::unix::fs::FileExt;
    let document = MemoryChainDocument::decode(manifest.as_bytes()).unwrap();
    let size: u64 = document.regions.iter().map(|region| region.len).sum();
    let pages = size / PAGE_SIZE;
    let read = |name: &agentrun_artifact_format::ObjectName| {
        fs::read(objects.join(name.to_string())).unwrap_or_default()
    };
    let mut map = agentrun_cow::OwnershipMap::new(size).unwrap();
    // Each page the part owns: its newest generation's ownership, and its data.
    let mut data: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    let mut seen = vec![false; pages as usize];
    for generation in document.generations[part.first as usize..=part.last as usize]
        .iter()
        .rev()
    {
        let owned = GenerationBitmap::decode(&read(&generation.owned.name), pages).unwrap();
        let zero = GenerationBitmap::decode(&read(&generation.zero.name), pages).unwrap();
        let raw = match &generation.data {
            GenerationData::Raw { object } => read(&object.name),
            _ => Vec::new(),
        };
        let mut rank = 0u64;
        for page in 0..pages {
            if !owned.get(page) {
                continue;
            }
            let is_zero = zero.get(page);
            let at = (rank * PAGE_SIZE) as usize;
            if !is_zero {
                rank += 1;
            }
            if seen[page as usize] {
                continue;
            }
            seen[page as usize] = true;
            if is_zero {
                map.set_range(page..page + 1, agentrun_cow::Ownership::Zero)
                    .unwrap();
            } else {
                map.set_range(page..page + 1, agentrun_cow::Ownership::Data)
                    .unwrap();
                let mut bytes = raw
                    .get(at..at + PAGE_SIZE as usize)
                    .map(<[u8]>::to_vec)
                    .unwrap_or_default();
                bytes.resize(PAGE_SIZE as usize, 0);
                data.insert(page, bytes);
            }
        }
    }
    let packing = agentrun_cow::Packing::of(&map);
    let device = fs::File::create(node).unwrap();
    device.set_len(packing.blocks() * PAGE_SIZE).unwrap();
    for (page, bytes) in &data {
        let at = packing.device_block(*page).unwrap();
        device.write_all_at(bytes, at * PAGE_SIZE).unwrap();
    }
    let digest = agentrun_identity::ObjectDigest::parse(&part.chain).unwrap();
    let header = agentrun_cow::DeltaHeader {
        size,
        sealed: true,
        parent_kind: agentrun_cow::delta::ParentKind::RawFile,
        parent_name: "memory.base".to_owned(),
        flush_policy: agentrun_cow::delta::FlushPolicy::Order,
        payload_cache: agentrun_cow::delta::PayloadCache::PageCache,
        level: 0,
        part_kind: agentrun_cow::delta::PartKind::RemoteDescriptor,
        allocate_ahead: 0,
        rebase: false,
        remote: Some(agentrun_cow::delta::RemotePart {
            digest: *digest.as_bytes(),
            first: part.first,
            last: part.last,
        }),
    };
    let _ = fs::remove_file(descriptor);
    agentrun_cow::file::write_descriptor(descriptor, &header, &map).unwrap();
}

/// What the fake remote process's publication steps did and will do.
#[derive(Debug, Default)]
pub struct PublisherState {
    /// The last outcome of each artifact's job: its step, its fence and the outcome.
    pub recorded: BTreeMap<ArtifactId, (StepKind, u64, serde_json::Value)>,
    /// Every step carried out (a replayed outcome is not one), in order.
    pub ran: Vec<(ArtifactId, StepKind, u64)>,
    /// Outcomes the next steps carried out answer, first first.
    pub outcomes: Vec<PublicationOutcome>,
    /// The next calls fail at the channel: retryable or not.
    pub down: Vec<bool>,
    /// Every outcome the node said it recorded.
    pub acknowledged: Vec<(ArtifactId, u64)>,
    /// Every cancel.
    pub cancelled: Vec<(ArtifactId, u64)>,
    /// Every abort of open uploads.
    pub aborted: Vec<std::collections::BTreeMap<String, String>>,
    /// Every step ordered, as its record.
    pub steps: Vec<serde_json::Value>,
    /// The publisher carries a running handoff's rounds.
    pub encodes_rounds: bool,
    /// Every round encoded: its checkpoint, its number, the chain of the round before (or the
    /// one the guest's memory stands on), whether it names its cut, and whether its parent is
    /// another checkpoint's chain.
    pub round_encodes: Vec<(ArtifactId, u32, Option<ContentDigest>, bool, bool)>,
    /// The root's chain that each of those rounds sends.
    pub round_roots: Vec<Option<agentrun_publication::LocalDisk>>,
    /// The memory chains the publisher's store holds whole.
    pub held_chains: Vec<agentrun_identity::ChainIdentity>,
    /// The next round encodes fail.
    pub round_encode_fails: u32,
    /// The rounds are encoded for real, into the node's publication store.
    pub round_encoder: Option<crate::subsystems::RoundEncoder>,
    /// Every stop encoded over rounds: its checkpoint and the chain of the last round.
    pub stop_encodes: Vec<(ArtifactId, agentrun_identity::ChainIdentity)>,
    /// The chain each of them answered, in the same order.
    pub stop_chains: Vec<agentrun_identity::ChainIdentity>,
    /// The next stop encodes fail.
    pub stop_encode_fails: u32,
    /// The step runner itself, which carries out every step.
    pub real: Option<Arc<RealSteps>>,
}

/// A registry that knows no copy.
#[derive(Clone, Copy, Debug)]
pub struct NoCopies;

impl agentrun_publication::target::CopyRegistry for NoCopies {
    async fn present(
        &self,
        _origin: &str,
        names: &[agentrun_artifact_format::ObjectName],
    ) -> Result<Vec<Option<agentrun_identity::CopyId>>, BoxError> {
        Ok(vec![None; names.len()])
    }
}

/// The step runner of the remote process, in this one, over the node's publication store and a
/// directory for an origin.
#[derive(Debug)]
pub struct RealSteps {
    runtime: tokio::runtime::Runtime,
    publisher: agentrun_publication::runner::Publisher<
        agentrun_publication::target::OriginTarget,
        NoCopies,
    >,
    origin: agentrun_origin::Origin,
    /// Which answer from here on is lost, the step having run: 1 the next, 0 none.
    pub lost: std::sync::atomic::AtomicU32,
}

impl RealSteps {
    /// The runner of a node with `settings`, its journal and its origin in `dir`.
    pub fn over(settings: &EngineSettings, dir: &Path) -> RealSteps {
        let origin = agentrun_origin::DirectoryOrigin::new("o1", &dir.join("origin")).unwrap();
        let origin = agentrun_origin::Origin::Directory(origin);
        let publisher = agentrun_publication::runner::Publisher::new(
            crate::entry::maintenance::publication_store(settings).unwrap(),
            agentrun_publication::journal::StepJournal::open(&dir.join("steps")).unwrap(),
            Arc::new(agentrun_publication::target::OriginTarget::new(
                origin.clone(),
            )),
            NoCopies,
            "agentrun-test 1",
            agentrun_publication::runner::StepLanes::default(),
        );
        RealSteps {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
            publisher,
            origin,
            lost: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// The answer of the `nth` step from here on is lost.
    pub fn lose_answer_of(&self, nth: u32) {
        self.lost.store(nth, Ordering::Relaxed);
    }

    fn publish(&self, fence: u64, step: PublicationStep) -> Result<serde_json::Value, BoxError> {
        let ran = self.runtime.block_on(self.publisher.publish(fence, step));
        let left = self.lost.load(Ordering::Relaxed);
        self.lost.store(left.saturating_sub(1), Ordering::Relaxed);
        if left == 1 {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a publication step".to_owned(),
                reason: "the answer was lost".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        let record = ran.map_err(BoxError::new)?;
        Ok(serde_json::to_value(&record.outcome).unwrap())
    }

    /// The object under `key` of the origin.
    pub fn fetch(&self, key: &str) -> Vec<u8> {
        self.runtime.block_on(async {
            let meta = self.origin.head(key).await.unwrap().expect(key);
            let bounds = agentrun_origin::ReadBounds {
                timeout: Duration::from_secs(5),
                deadline: None,
            };
            let mut stream = (self.origin.read_range(key, 0, meta.size, bounds))
                .await
                .unwrap();
            stream.collect().await.unwrap().to_vec()
        })
    }

    /// How many objects the origin holds under `prefix`.
    pub fn stored(&self, prefix: &str) -> usize {
        self.runtime.block_on(async {
            let mut stored = 0;
            let mut token: Option<String> = None;
            loop {
                let page = self.origin.list(prefix, token.as_deref()).await.unwrap();
                stored += page.objects.len();
                match page.next {
                    Some(next) => token = Some(next),
                    None => return stored,
                }
            }
        })
    }
}

/// The fake remote process's publication steps: each outcome is recorded under its fence
/// before it is answered, and answered again to a request for the same step and fence.
#[derive(Debug, Default)]
pub struct FakePublisher {
    pub state: Mutex<PublisherState>,
    /// The objects of the node's publication store, which a stop's encode writes.
    pub objects: PathBuf,
}

impl FakePublisher {
    /// The steps of `kind` carried out for `artifact`.
    pub fn ran(&self, artifact: ArtifactId, kind: StepKind) -> usize {
        self.state
            .lock()
            .ran
            .iter()
            .filter(|(a, k, _)| *a == artifact && *k == kind)
            .count()
    }
}

impl crate::subsystems::Publication for FakePublisher {
    fn stop(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn publish(
        &self,
        _sandbox: SandboxId,
        artifact: ArtifactId,
        fence: u64,
        step: &serde_json::Value,
    ) -> Result<serde_json::Value, BoxError> {
        let value = step.clone();
        let step: PublicationStep = serde_json::from_value(step.clone()).unwrap();
        assert_eq!(step.artifact_id(), artifact);
        let mut state = self.state.lock();
        state.steps.push(value);
        if !state.down.is_empty() {
            let retryable = state.down.remove(0);
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a publication step".to_owned(),
                reason: "the remote process is down".to_owned(),
                retryable,
                location: snafu::location!(),
            }));
        }
        if let Some(real) = state.real.clone() {
            drop(state);
            return real.publish(fence, step);
        }
        if let Some((kind, recorded, outcome)) = state.recorded.get(&artifact) {
            if *recorded == fence && *kind == step.kind() {
                return Ok(outcome.clone());
            }
            if *recorded > fence {
                return Err(BoxError::new(crate::EngineError::RemoteRefused {
                    what: "a publication step".to_owned(),
                    reason: "a request below the fence".to_owned(),
                    retryable: false,
                    location: snafu::location!(),
                }));
            }
        }
        let outcome = if state.outcomes.is_empty() {
            match &step {
                PublicationStep::Encode(_) => PublicationOutcome::Encoded {
                    content: EncodedContent {
                        manifest_digest: ContentDigest::of_bytes(artifact.to_string().as_bytes()),
                        manifest: "{}".to_owned(),
                        memory_chain: None,
                        rootfs_chain: None,
                        objects: 1,
                        bytes: 1,
                    },
                },
                PublicationStep::Send(order) => PublicationOutcome::Sent {
                    location: format!("origin://test/roots/{}", order.manifest_digest),
                    objects: Vec::new(),
                    sent_bytes: 1,
                    present_bytes: 0,
                },
                PublicationStep::Round(_) | PublicationStep::Stop(_) => {
                    unreachable!("a handoff's generation is no job's step")
                }
            }
        } else {
            state.outcomes.remove(0)
        };
        let value = serde_json::to_value(&outcome).unwrap();
        state.ran.push((artifact, step.kind(), fence));
        state
            .recorded
            .insert(artifact, (step.kind(), fence, value.clone()));
        Ok(value)
    }

    fn acknowledge(&self, artifact: ArtifactId, fence: u64) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        state.acknowledged.push((artifact, fence));
        match &state.real {
            Some(real) => (real.publisher.acknowledge(artifact, fence)).map_err(BoxError::new),
            None => Ok(()),
        }
    }

    fn cancel(&self, artifact: ArtifactId, fence: u64) -> Result<(), BoxError> {
        self.state.lock().cancelled.push((artifact, fence));
        Ok(())
    }

    fn abort_uploads(
        &self,
        uploads: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), BoxError> {
        self.state.lock().aborted.push(uploads.clone());
        Ok(())
    }

    fn encodes_rounds(&self) -> bool {
        self.state.lock().encodes_rounds
    }

    fn encode_stop(
        &self,
        stop: &crate::subsystems::StopEncode<'_>,
    ) -> Result<agentrun_identity::ChainIdentity, BoxError> {
        let mut state = self.state.lock();
        if state.stop_encode_fails > 0 {
            state.stop_encode_fails -= 1;
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a stop's encode".to_owned(),
                reason: "an injected failure".to_owned(),
                retryable: false,
                location: snafu::location!(),
            }));
        }
        state.stop_encodes.push((stop.artifact, stop.parent));
        let chain = match &state.round_encoder {
            Some(encoder) => encoder.encode_stop(stop)?,
            // Two generations: the rounds' and the stop's.
            None => stored_chain(&self.objects, stop.artifact, true, &[3, 5]),
        };
        state.stop_chains.push(chain);
        Ok(chain)
    }

    fn holds_chain(&self, chain: agentrun_identity::ChainIdentity) -> bool {
        let state = self.state.lock();
        match &state.round_encoder {
            Some(encoder) => encoder.holds(chain),
            None => state.held_chains.contains(&chain),
        }
    }

    fn encode_round(
        &self,
        round: &crate::subsystems::RoundEncode<'_>,
    ) -> Result<crate::subsystems::EncodedRound, BoxError> {
        let mut state = self.state.lock();
        assert!(round.dir.join("round.memory").is_file());
        state.round_encodes.push((
            round.artifact,
            round.round,
            round.parent,
            round.root.is_some(),
            round.lineage,
        ));
        state.round_roots.push(round.root.cloned());
        if state.round_encode_fails > 0 {
            state.round_encode_fails -= 1;
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a round's encode".to_owned(),
                reason: "an injected failure".to_owned(),
                retryable: false,
                location: snafu::location!(),
            }));
        }
        if let Some(encoder) = &state.round_encoder {
            return encoder.encode(round);
        }
        Ok(crate::subsystems::EncodedRound {
            memory_chain: ContentDigest::of_bytes(
                format!("{}:{}", round.artifact, round.round).as_bytes(),
            ),
            rootfs_chain: None,
            rootfs_base: None,
        })
    }
}

/// A fake durable origin: objects by digest, each a file the fetch copies.
#[derive(Debug, Default)]
pub struct FakeRemote {
    /// Each object's file.
    pub objects: Mutex<BTreeMap<String, PathBuf>>,
    /// The fetches asked.
    pub fetches: AtomicU64,
    /// What each fetch asked is for, in the order asked.
    pub purposes: Mutex<Vec<crate::subsystems::FetchPurpose>>,
    /// How long each fetch takes.
    pub delay: Mutex<Duration>,
    /// The fetches their callers gave up.
    pub given_up: AtomicU64,
    /// The documents a peer serves, by digest.
    pub peer_documents: Mutex<BTreeMap<String, Vec<u8>>>,
    /// Every peer fetch of objects asked.
    pub peer_fetches: Mutex<Vec<agentrun_node_channel::records::peer::PeerObjectsFetch>>,
    /// The incarnations that send the first object they are asked for and no other.
    pub peers_that_stop: Mutex<std::collections::HashSet<String>>,
    /// The objects the hydration store holds already, by digest.
    pub hydrated: Mutex<std::collections::BTreeSet<String>>,
    /// Every flatten asked.
    pub flattens: Mutex<Vec<agentrun_node_channel::records::jobs::FlattenJob>>,
    /// Whether it serves the flat memory build's flattens.
    pub serves_flattens: std::sync::atomic::AtomicBool,
    /// Every flatten's cancel asked, by key.
    pub flatten_cancels: Mutex<Vec<String>>,
    /// So many cancels of a flatten are refused, as while one still stops.
    pub refuses_flatten_cancels: std::sync::atomic::AtomicUsize,
    /// While set, a flatten gives no answer: whether it runs on is not known.
    pub loses_flattens: std::sync::atomic::AtomicBool,
    /// Whether it serves the hydration's fills.
    pub serves_fills: std::sync::atomic::AtomicBool,
    /// So many of the next fills and fetches panic.
    pub panics: std::sync::atomic::AtomicUsize,
    /// Every fill asked.
    pub fills: Mutex<Vec<agentrun_node_channel::records::jobs::HydrationJob>>,
    /// Every fill's cancel asked, by key.
    pub fill_cancels: Mutex<Vec<String>>,
    /// The bytes a fill brings, by object name; an object it lacks fails.
    pub fill_objects: Mutex<BTreeMap<String, Vec<u8>>>,
    /// Where a fill writes what it brings: the hydration store's directory.
    pub fill_into: Mutex<Option<PathBuf>>,
    /// Whether a fill waits, before it writes anything, until [`FakeRemote::release_fills`].
    pub fill_paused: Mutex<bool>,
    fill_released: parking_lot::Condvar,
    /// Every set of ranges withdrawn.
    pub forgets: Mutex<Vec<agentrun_node_channel::records::jobs::ForgetRanges>>,
    /// Whether it lets go of nothing.
    pub refuses_forgets: std::sync::atomic::AtomicBool,
    /// The objects an import brings into its attempt, by name; none fails every import.
    pub import_objects: Mutex<Option<BTreeMap<String, Vec<u8>>>>,
    /// The imports root, where an import writes its attempt.
    pub import_into: Mutex<Option<PathBuf>>,
    /// Every import asked.
    pub imports: Mutex<Vec<agentrun_node_channel::records::peer::PeerImport>>,
    /// Every import's cancel asked.
    pub import_cancels: Mutex<Vec<agentrun_identity::OperationId>>,
    /// Whether a cancel answers that the import's writer is busy.
    pub cancels_busy: std::sync::atomic::AtomicBool,
}

impl FakeRemote {
    fn panics_now(&self) {
        let one_less = |left: usize| left.checked_sub(1);
        let left = (self.panics).fetch_update(Ordering::SeqCst, Ordering::SeqCst, one_less);
        assert!(left.is_err(), "a panic a test asked for");
    }

    /// Lets the fills a pause holds go on, and the fills after them run at once.
    pub fn release_fills(&self) {
        *self.fill_paused.lock() = false;
        self.fill_released.notify_all();
    }

    /// Publishes every file of `dir` as an object named `<prefix>/<file name>`; answers the
    /// closure's files.
    pub fn publish_dir(&self, dir: &Path, prefix: &str) -> Vec<crate::subsystems::RemoteFile> {
        let mut files = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let digest = format!("{prefix}/{name}");
            let size = entry.metadata().unwrap().len();
            self.objects.lock().insert(digest.clone(), entry.path());
            files.push(crate::subsystems::RemoteFile {
                digest,
                size,
                name,
                source: None,
            });
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    }
}

impl crate::subsystems::RemoteStore for FakeRemote {
    fn fetch(
        &self,
        files: &[crate::subsystems::RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &crate::subsystems::FetchPurpose,
    ) -> Result<u64, BoxError> {
        let never = crate::subsystems::CancelFlag::new();
        self.fetch_unless(files, into, deadline_unix_ms, reader, purpose, &never)
    }

    fn fetch_unless(
        &self,
        files: &[crate::subsystems::RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        purpose: &crate::subsystems::FetchPurpose,
        cancel: &crate::subsystems::CancelFlag,
    ) -> Result<u64, BoxError> {
        let refused = |reason: String| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "a fetch".to_owned(),
                reason,
                retryable: false,
                location: snafu::location!(),
            })
        };
        self.fetches.fetch_add(1, Ordering::SeqCst);
        self.purposes.lock().push(purpose.clone());
        self.panics_now();
        // The delay ends with the caller's interest, as a real fetch does.
        let until = Instant::now() + *self.delay.lock();
        while Instant::now() < until {
            if cancel.is_cancelled() {
                self.given_up.fetch_add(1, Ordering::SeqCst);
                return Err(refused("its caller gave it up".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut bytes = 0;
        for file in files {
            let Some(source) = self.objects.lock().get(&file.digest).cloned() else {
                return Err(refused(format!("the origin holds no {}", file.digest)));
            };
            // A link where it can: the origin's files are whole and never change.
            let to = into.join(&file.name);
            bytes += match fs::hard_link(&source, &to) {
                Ok(()) => file.size,
                Err(_) => fs::copy(&source, &to).unwrap(),
            };
        }
        Ok(bytes)
    }

    fn fetch_peer_document(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerDocumentFetch,
    ) -> Result<Vec<u8>, BoxError> {
        self.peer_documents
            .lock()
            .get(&fetch.digest.to_string())
            .cloned()
            .ok_or_else(|| {
                BoxError::new(crate::EngineError::RemoteRefused {
                    what: "a peer's document".to_owned(),
                    reason: format!("the peer holds no {}", fetch.digest),
                    retryable: false,
                    location: snafu::location!(),
                })
            })
    }

    fn fetch_peer_objects(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerObjectsFetch,
    ) -> Result<agentrun_node_channel::records::peer::PeerFetched, BoxError> {
        self.peer_fetches.lock().push(fetch.clone());
        let mut hydrated = self.hydrated.lock();
        let stops = self.peers_that_stop.lock().contains(&fetch.source.instance);
        let mut fetched_bytes = 0;
        let mut held = Vec::new();
        for (n, object) in fetch.objects.iter().enumerate() {
            if !(stops && n > 0) && hydrated.insert(object.digest.to_string()) {
                fetched_bytes += object.size;
            }
            if hydrated.contains(&object.digest.to_string()) {
                held.push(*object);
            }
        }
        Ok(agentrun_node_channel::records::peer::PeerFetched {
            objects: held.iter().map(|object| object.digest).collect(),
            bytes: held.iter().map(|object| object.size).sum(),
            fetched_bytes,
            failure: stops.then(|| "the peer went away".to_owned()),
        })
    }

    /// Writes the output as holes of the chain's size where each generation's bitmaps are in one
    /// of the job's roots, as the remote process's decode of a chain of zero pages would: like
    /// it, the fake reads no VMM state.
    fn flatten(
        &self,
        job: &agentrun_node_channel::records::jobs::FlattenJob,
    ) -> Result<agentrun_node_channel::records::jobs::FlattenOutcome, BoxError> {
        use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenOutcome};
        self.flattens.lock().push(job.clone());
        if self.loses_flattens.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::invalid(
                "the connection was lost",
            )));
        }
        let document =
            agentrun_artifact_format::MemoryChainDocument::decode(job.manifest.as_bytes())
                .map_err(BoxError::new)?;
        let document = document.document();
        let mut names = Vec::new();
        for generation in &document.generations {
            names.push(generation.owned.name.to_string());
            names.push(generation.zero.name.to_string());
        }
        let missing = names
            .iter()
            .find(|name| !job.roots.iter().any(|root| root.join(name).is_file()));
        let end = match missing {
            Some(name) => FlattenEnd::Failed {
                reason: format!("{name} is not held whole in the flatten's roots"),
                retryable: true,
                out_of_space: false,
            },
            None if job.into.is_some() => {
                // A flatten into a layer seals the node's empty layer as the filled part the
                // job's generations name; the fake fills no page, so every page reads its base.
                let file = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&job.output)
                    .unwrap();
                let io = agentrun_cow::PositionalIo::new(file);
                let mut header = agentrun_cow::file::read_header(&io).unwrap();
                let generations = job
                    .onto
                    .as_ref()
                    .map(|onto| onto.generations.clone())
                    .unwrap_or_default();
                let identity =
                    agentrun_artifact_format::MemoryChainDocument::decode(job.manifest.as_bytes())
                        .unwrap()
                        .identity();
                // A layer filled in steps is the part from the first step's first generation,
                // and only its last step seals it.
                let steps = job.into.as_ref().and_then(|into| into.steps);
                header.remote = Some(agentrun_cow::delta::RemotePart {
                    digest: *identity.as_bytes(),
                    first: steps.map_or_else(
                        || generations.first().copied().unwrap_or(0),
                        |steps| steps.first,
                    ),
                    last: generations.last().copied().unwrap_or(0),
                });
                if steps.is_none_or(|steps| steps.seal) {
                    let map = agentrun_cow::OwnershipMap::new(header.size).unwrap();
                    agentrun_cow::file::write_seal_tail(&io, &header, &map.encode_crc_table())
                        .unwrap();
                }
                FlattenEnd::Flattened {
                    image_bytes: header.size,
                    data_pages: 0,
                    zero_pages: 0,
                    written_bytes: 0,
                    verified_bytes: 0,
                }
            }
            None => {
                let bytes = document.total_pages() * agentrun_artifact_format::PAGE_SIZE;
                fs::File::create(&job.output)
                    .and_then(|file| file.set_len(bytes))
                    .unwrap();
                FlattenEnd::Flattened {
                    image_bytes: bytes,
                    data_pages: 0,
                    zero_pages: document.total_pages(),
                    written_bytes: 0,
                    verified_bytes: 0,
                }
            }
        };
        Ok(FlattenOutcome {
            version: agentrun_node_channel::records::RecordVersion::CURRENT,
            key: job.key.clone(),
            end,
        })
    }

    fn flattens(&self) -> bool {
        self.serves_flattens.load(Ordering::SeqCst)
    }

    /// Writes the import's objects and a root into its attempt, as the remote process's
    /// worker does; fails where no objects are set.
    fn import_peer(
        &self,
        import: &agentrun_node_channel::records::peer::PeerImport,
    ) -> Result<agentrun_node_channel::records::peer::PeerImported, BoxError> {
        self.imports.lock().push(import.clone());
        let Some(objects) = self.import_objects.lock().clone() else {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "an import".to_owned(),
                reason: "the peer holds no closure".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        };
        let dir = self
            .import_into
            .lock()
            .clone()
            .unwrap()
            .join("attempts")
            .join(import.attempt.to_string());
        fs::create_dir_all(dir.join("objects")).unwrap();
        let mut bytes = 0;
        for (name, data) in &objects {
            fs::write(dir.join("objects").join(name), data).unwrap();
            bytes += data.len() as u64;
        }
        fs::write(dir.join("root"), b"root").unwrap();
        Ok(agentrun_node_channel::records::peer::PeerImported {
            attempt: import.attempt,
            artifact: import.artifact,
            manifest: import.manifest,
            root: import.root,
            objects: u32::try_from(objects.len()).unwrap(),
            bytes,
            fetched_bytes: bytes,
        })
    }

    /// Leaves the cancel marker in the attempt, or answers a busy writer.
    fn cancel_peer_import(
        &self,
        cancel: &agentrun_node_channel::records::peer::CancelPeerImport,
    ) -> Result<(), BoxError> {
        self.import_cancels.lock().push(cancel.attempt);
        if let Some(root) = self.import_into.lock().clone() {
            let dir = root.join("attempts").join(cancel.attempt.to_string());
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join(agentrun_node_channel::records::peer::IMPORT_CANCELLED),
                b"",
            )
            .unwrap();
        }
        if self.cancels_busy.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a cancel".to_owned(),
                reason: "the import's writer is busy".to_owned(),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        Ok(())
    }

    fn cancel_flatten(&self, key: &str) -> Result<(), BoxError> {
        self.flatten_cancels.lock().push(key.to_owned());
        let refused = (self.refuses_flatten_cancels).fetch_update(
            Ordering::SeqCst,
            Ordering::SeqCst,
            |left| left.checked_sub(1),
        );
        match refused {
            Ok(_) => Err(BoxError::new(crate::EngineError::invalid(
                "a flatten is still stopping",
            ))),
            Err(_) => Ok(()),
        }
    }

    /// Writes each object the fill's sources hold into the hydration store's directory, as
    /// `<name>`; an object already there is held, one asked by extents is warmed and written
    /// nowhere, one the sources lack fails.
    fn fill(
        &self,
        job: &agentrun_node_channel::records::jobs::HydrationJob,
    ) -> Result<agentrun_node_channel::records::jobs::HydratorOutcome, BoxError> {
        use agentrun_node_channel::records::RecordVersion;
        use agentrun_node_channel::records::jobs::{Fate, HydratorOutcome, ObjectFate};
        self.fills.lock().push(job.clone());
        self.panics_now();
        {
            let mut paused = self.fill_paused.lock();
            while *paused {
                self.fill_released.wait(&mut paused);
            }
        }
        let into = self.fill_into.lock().clone().unwrap();
        fs::create_dir_all(&into).unwrap();
        let objects = job
            .objects
            .iter()
            .map(|object| {
                let name = object.name.to_string();
                let path = into.join(&name);
                let fate = if path.exists() {
                    Fate::Held
                } else if !object.extents.is_empty() && self.fill_objects.lock().contains_key(&name)
                {
                    // Extents warm the sparse cache; nothing lands in the store.
                    Fate::Warmed {
                        fetched_bytes: object.extents.iter().map(|extent| extent.length).sum(),
                    }
                } else if let Some(bytes) = self.fill_objects.lock().get(&name) {
                    fs::write(&path, bytes).unwrap();
                    Fate::Filled
                } else {
                    Fate::Failed {
                        reason: "the origin holds no such object".to_owned(),
                    }
                };
                ObjectFate {
                    name: object.name,
                    fate,
                }
            })
            .collect();
        // A hot fill warms one range of 64 KiB, named by its key.
        let hot = job.hot.as_ref().map(|_| {
            let digest = agentrun_identity::ObjectDigest::of_bytes(job.key.as_bytes());
            agentrun_node_channel::records::jobs::HotOutcome {
                ranges: vec![agentrun_node_channel::records::jobs::HotRange {
                    kind: job.kind,
                    source: "manifest".to_owned(),
                    name: agentrun_artifact_format::ObjectName::Content(digest),
                    size: 1 << 20,
                    extents: vec![agentrun_node_channel::records::backing::LogicalExtent {
                        offset: 0,
                        length: 64 << 10,
                    }],
                }],
                held_bytes: 0,
                fetched_bytes: 64 << 10,
                cut_bytes: 4 << 10,
                failure: None,
            }
        });
        Ok(HydratorOutcome {
            version: RecordVersion::CURRENT,
            objects,
            hot,
        })
    }

    fn forget(
        &self,
        ranges: &agentrun_node_channel::records::jobs::ForgetRanges,
    ) -> Result<u64, BoxError> {
        self.forgets.lock().push(ranges.clone());
        if self.refuses_forgets.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::EngineError::invalid(
                "the remote process is restarting",
            )));
        }
        Ok(ranges
            .ranges
            .iter()
            .flat_map(|range| &range.extents)
            .map(|extent| extent.length)
            .sum())
    }

    fn fills(&self) -> bool {
        self.serves_fills.load(Ordering::SeqCst)
    }

    fn cancel_fill(&self, key: &str) -> Result<(), BoxError> {
        self.fill_cancels.lock().push(key.to_owned());
        Ok(())
    }
}

/// The pages of a chain [`memory_chain`] makes.
pub const CHAIN_PAGES: u64 = 4;

/// A memory chain of [`CHAIN_PAGES`] pages, one generation for each of `fills`, oldest first,
/// each owning every page with data pages of its fill (chains of one first fill share their
/// oldest generation), whose first reads were page 1. Its objects and document are written where
/// the node keeps what it installed, the data objects only where `with_data`. Answers its identity.
pub fn memory_chain(
    node: &FakeNode,
    with_data: bool,
    fills: &[u8],
) -> agentrun_identity::ChainIdentity {
    let objects = node.settings.data_dir.join("published").join("objects");
    let subject = ArtifactId::new_v7(false, tenant());
    stored_chain(&objects, subject, with_data, fills)
}

/// The chain of a running handoff's rounds, as the publisher leaves it in its store.
pub fn rounds_chain(node: &FakeNode) -> agentrun_identity::ChainIdentity {
    let subject = ArtifactId::new_v7(false, tenant());
    stored_chain(&node.publisher.objects, subject, true, &[9])
}

/// [`memory_chain`] of the checkpoint `subject`, written into `objects`.
pub fn stored_chain(
    objects: &Path,
    subject: ArtifactId,
    with_data: bool,
    fills: &[u8],
) -> agentrun_identity::ChainIdentity {
    use agentrun_artifact_format::{
        ChainObject, Generation, GenerationBitmap, GenerationData, MemoryChainDocument, ObjectName,
        PAGE_SIZE, PageRun, Region, VmmIdentity,
    };
    use agentrun_identity::ObjectDigest;
    const PAGES: u64 = CHAIN_PAGES;
    fs::create_dir_all(objects).unwrap();
    let written = |bytes: &[u8], write: bool| {
        let object = ChainObject {
            media_type: "application/octet-stream".to_owned(),
            name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
            size: bytes.len() as u64,
        };
        if write {
            fs::write(objects.join(object.name.to_string()), bytes).unwrap();
        }
        object
    };
    let mut owned = GenerationBitmap::new(PAGES);
    for page in 0..PAGES {
        owned.set(page);
    }
    let generations: Vec<Generation> = fills
        .iter()
        .map(|fill| Generation {
            owned: written(&owned.encode(), true),
            zero: written(&GenerationBitmap::new(PAGES).encode(), true),
            data: GenerationData::Raw {
                object: written(&vec![*fill; (PAGES * PAGE_SIZE) as usize], with_data),
            },
            owned_pages: PAGES,
            zero_pages: 0,
        })
        .collect();
    let frozen = MemoryChainDocument {
        minimum_reader_major: 2,
        subject,
        regions: vec![Region {
            guest_base: 0,
            len: PAGES * PAGE_SIZE,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations,
        state: written(b"vmm state", true),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: vec![PageRun {
            first_page: 1,
            pages: 1,
        }],
    }
    .freeze()
    .unwrap();
    let chain = frozen.identity();
    let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    fs::write(objects.join(name.to_string()), frozen.bytes()).unwrap();
    chain
}

/// Settings of a node over its data directory and `data-2` in it.
pub fn two_data_dirs(settings: &mut EngineSettings) {
    settings.data_dirs = vec![settings.data_dir.clone(), settings.data_dir.join("data-2")];
}

impl FakeNode {
    /// A node, started and serving.
    pub fn new() -> FakeNode {
        FakeNode::with(TemplateHooks::default(), |_| {})
    }

    /// A node that lays out its starts over local disk chains in its directory, started and
    /// serving.
    pub fn local() -> FakeNode {
        FakeNode::build(TemplateHooks::default(), |_| {}, true, None)
    }

    /// [`FakeNode::local`] whose assembly serves published closures from the fake remote
    /// process's backings ([`FakeNode::backings`]).
    pub fn served() -> FakeNode {
        FakeNode::build_with(TemplateHooks::default(), |_| {}, true, None, true, false)
    }

    /// [`FakeNode::served`] over a backend that captures memory as Firecracker does, whose
    /// assembly lays memory out in layers: a part of a served chain maps from its device.
    pub fn served_layered() -> FakeNode {
        FakeNode::served_layered_with(|_| {})
    }

    /// [`FakeNode::served_layered`] with its settings changed by `tune`.
    pub fn served_layered_with(tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build_with(TemplateHooks::default(), tune, true, None, true, true)
    }

    /// [`FakeNode::served`] with its settings changed by `tune`.
    pub fn served_with(tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build_with(TemplateHooks::default(), tune, true, None, true, false)
    }

    /// [`FakeNode::local`] over a backend that captures memory as Firecracker does: an image
    /// only at a booted guest's first capture, layers after; the assembly stands each guest's
    /// memory writer.
    pub fn layered() -> FakeNode {
        FakeNode::layered_with(|_| {})
    }

    /// [`FakeNode::layered`] with its settings changed by `tune`.
    pub fn layered_with(tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build_with(TemplateHooks::default(), tune, true, None, false, true)
    }

    /// [`FakeNode::local`] whose template's guest holds `hooks`.
    pub fn local_hooked(hooks: TemplateHooks) -> FakeNode {
        FakeNode::build(hooks, |_| {}, true, None)
    }

    /// [`FakeNode::local`] with its settings changed by `tune`.
    pub fn local_with(tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build(TemplateHooks::default(), tune, true, None)
    }

    /// A node whose template's guest holds `hooks`, with its settings changed by `tune`.
    pub fn with(hooks: TemplateHooks, tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build(hooks, tune, false, None)
    }

    /// [`FakeNode::local`] that runs the mount plane `mounts`.
    pub fn local_with_mounts(mounts: Arc<dyn crate::subsystems::MountPlane>) -> FakeNode {
        FakeNode::local_mounting(mounts, |_| {})
    }

    /// [`FakeNode::local_with_mounts`] with its settings changed by `tune`.
    pub fn local_mounting(
        mounts: Arc<dyn crate::subsystems::MountPlane>,
        tune: impl FnOnce(&mut EngineSettings),
    ) -> FakeNode {
        FakeNode::build(TemplateHooks::default(), tune, true, Some(mounts))
    }

    /// [`FakeNode::local`] with its settings changed by `tune`.
    pub fn local_tuned(tune: impl FnOnce(&mut EngineSettings)) -> FakeNode {
        FakeNode::build(TemplateHooks::default(), tune, true, None)
    }

    /// [`FakeNode::local_with_mounts`] with its settings changed by `tune`.
    pub fn local_with_mounts_tuned(
        mounts: Arc<dyn crate::subsystems::MountPlane>,
        tune: impl FnOnce(&mut EngineSettings),
    ) -> FakeNode {
        FakeNode::build(TemplateHooks::default(), tune, true, Some(mounts))
    }

    /// A node whose template's guest holds `hooks` and that runs the mount plane `mounts`.
    pub fn with_mounts(
        hooks: TemplateHooks,
        mounts: Arc<dyn crate::subsystems::MountPlane>,
    ) -> FakeNode {
        FakeNode::build(hooks, |_| {}, false, Some(mounts))
    }

    fn build(
        hooks: TemplateHooks,
        tune: impl FnOnce(&mut EngineSettings),
        local: bool,
        mounts: Option<Arc<dyn crate::subsystems::MountPlane>>,
    ) -> FakeNode {
        FakeNode::build_with(hooks, tune, local, mounts, false, false)
    }

    fn build_with(
        hooks: TemplateHooks,
        tune: impl FnOnce(&mut EngineSettings),
        local: bool,
        mounts: Option<Arc<dyn crate::subsystems::MountPlane>>,
        served: bool,
        layered: bool,
    ) -> FakeNode {
        // A local assembly reads a payload's written allocation by its extents, and so does the
        // cut of any node's root drive.
        let dir = extent_dir("n");
        let devices = dir.path().join("devices");
        fs::create_dir_all(&devices).unwrap();
        let backings = Arc::new(FakeBackings {
            dir: devices,
            objects: dir.path().join("published").join("objects"),
            ..FakeBackings::default()
        });
        let mut settings =
            EngineSettings::new(dir.path(), dir.path().join("run"), dir.path(), ceiling());
        settings.settle_deadline = Duration::from_millis(300);
        settings.resume_release_wait = Duration::from_millis(50);
        settings.seal_retry_gap = Duration::from_millis(1);
        settings.agent_probe_check_bound = Duration::from_millis(50);
        settings.orphan_age_guard = Duration::ZERO;
        // A native start takes a network slot of the launch ledger and of the charge.
        settings.max_network_slots = 64;
        settings.startup_build.settle_wait = Duration::ZERO;
        tune(&mut settings);
        let host = FakeHost::default();
        if layered {
            host.firecracker_memory();
        }
        let local = local.then(|| {
            let mut local_settings = crate::subsystems::LocalSettings::new(
                dir.path(),
                dir.path().join("templates"),
                MEMORY_FILE,
            );
            local_settings.layered_memory = layered;
            local_settings.served_memory.pager = true;
            local_settings.data_dirs = settings.data_dirs.clone();
            let assembly = crate::subsystems::LocalAssembly::open(local_settings).unwrap();
            assembly
                .install_template(crate::subsystems::TemplateRecord {
                    reference: TEMPLATE.to_owned(),
                    identity: Some(serde_json::json!({ "root": "sha256:test" })),
                    spec: sdk_spec(&dir.path().display().to_string()),
                    disk_mib: 1_024,
                    disk_base: None,
                    kernel: None,
                    boot_args: "console=off".to_owned(),
                    before_checkpoint: hooks.before_checkpoint,
                    after_restore: hooks.after_restore,
                    agent_wire: 1,
                    network_adapter_profile_version: 1,
                    chains: None,
                })
                .unwrap();
            let assembly = if served {
                assembly.with_backings(
                    Arc::clone(&backings) as Arc<dyn crate::subsystems::ServedBackings>
                )
            } else {
                assembly
            };
            Arc::new(assembly)
        });
        let mut node = FakeNode {
            local,
            backings,
            disk: Arc::new(FakeDisk::default()),
            remote: Arc::new(FakeRemote::default()),
            publisher: Arc::new(FakePublisher {
                objects: crate::entry::maintenance::publication_root(&settings).join("objects"),
                ..FakePublisher::default()
            }),
            network: Arc::new(FakeNetwork {
                journal: host.journal.clone(),
                ..FakeNetwork::default()
            }),
            archives: Arc::new(FakeArchives::default()),
            far: None,
            lists: None,
            mounts: mounts.clone(),
            sessions: None,
            identity: StoreIdentity {
                instance: InstanceId::from_uuid(Uuid::now_v7()),
                boot_id: "boot-1".to_owned(),
            },
            guest: Arc::new(FakeGuest {
                host: host.clone(),
                script: Arc::default(),
                daemons: Arc::default(),
                network: Arc::default(),
            }),
            assembly: Arc::new(FakeAssembly {
                dir: dir.path().to_path_buf(),
                hooks,
                released: Mutex::new(Vec::new()),
                ran_again: Mutex::new(Vec::new()),
                hurries: Mutex::new(Vec::new()),
                seals_until_hurried: std::sync::atomic::AtomicBool::new(false),
                published: Mutex::new(Vec::new()),
                pulled: Mutex::new(Vec::new()),
            }),
            host,
            clock: ManualClock::new(START_MS),
            settings,
            engine: None,
            cpu_catalog: None,
            policies: crate::policies::PolicyCatalog::in_memory(),
            dir,
        };
        *node.guest.network.lock() = Arc::downgrade(&node.network);
        node.boot();
        node
    }

    /// Builds the engine over the directory and the host, and starts it.
    pub fn boot(&mut self) {
        let engine = self.open();
        engine.start().unwrap();
        self.engine = Some(engine);
    }

    /// Builds the engine without recovering.
    pub fn open(&self) -> Engine<FakeDriver> {
        let store = Engine::<FakeDriver>::open_store(
            StoreConfig::new(self.dir.path()),
            self.identity.clone(),
            &self.settings,
        )
        .unwrap();
        let key = load_or_create_owner_key(self.dir.path()).unwrap();
        let driver = FakeDriver::new(self.host.clone(), key.clone(), self.dir.path());
        let identity = NodeIdentity::establish(
            &store,
            NodeId::parse("node1").unwrap(),
            self.identity.instance,
            key,
        )
        .unwrap();
        let mut parts = EngineParts::new(
            self.settings.clone(),
            store,
            driver,
            identity,
            Arc::clone(&self.guest) as Arc<dyn GuestAgent>,
            match &self.local {
                Some(local) => Arc::clone(local) as Arc<dyn StartAssembly>,
                None => Arc::clone(&self.assembly) as Arc<dyn StartAssembly>,
            },
        );
        parts.clock = Arc::new(self.clock.clone());
        parts.remote = Arc::clone(&self.remote) as Arc<dyn crate::subsystems::RemoteStore>;
        parts.disk = Arc::clone(&self.disk) as Arc<dyn crate::flat::DiskMeter>;
        parts.publication = Arc::clone(&self.publisher) as Arc<dyn crate::subsystems::Publication>;
        parts.network = Arc::clone(&self.network) as Arc<dyn crate::subsystems::NetworkPlane>;
        parts.archives = Arc::clone(&self.archives) as Arc<dyn crate::subsystems::ArchiveAuthority>;
        if let Some(mounts) = &self.mounts {
            parts.mounts = Arc::clone(mounts);
        }
        if let Some(far) = &self.far {
            parts.version_cell = Arc::clone(far) as _;
            parts.version_origin = Arc::clone(far) as _;
        }
        if let Some(lists) = &self.lists {
            parts.version_index = Arc::clone(lists) as _;
        }
        if let Some(sessions) = &self.sessions {
            parts.sessions = Arc::clone(sessions);
        }
        parts.cpu_catalog = self.cpu_catalog.clone();
        parts.policies = Some(self.policies.clone());
        Engine::new(parts).unwrap()
    }

    /// The engine.
    pub fn engine(&self) -> &Engine<FakeDriver> {
        self.engine.as_ref().unwrap()
    }

    /// Waits until the guest of `sandbox` was told all that it is being told of its last capture.
    pub fn heard(&self, sandbox: SandboxId) {
        let until = Instant::now() + Duration::from_secs(60);
        let counterparts = &self.engine().core.counterparts;
        assert!(counterparts.wait(&sandbox, until, &|| false), "still told");
    }

    /// The control process dies where it stands.
    pub fn crash(&mut self) {
        if let Some(engine) = self.engine.take() {
            engine.halt();
        }
    }

    /// Makes the checkpoint `artifact` of `id` a held capture's diff over the rounds' chain
    /// `parent`, with its encode owed, as a running handoff's stop leaves it.
    pub fn owe_over_rounds(
        &self,
        id: SandboxId,
        artifact: ArtifactId,
        parent: agentrun_identity::ChainIdentity,
    ) {
        let core = &self.engine().core;
        let checkpoint = crate::entry::create::load_checkpoint(core, &artifact).unwrap();
        let sealing = core.store.begin_sealing(agentrun_node_store::SealingStep {
            sandbox_id: id,
            artifact_id: artifact,
            directory: checkpoint.directory.clone(),
        });
        crate::entry::encode::owe_encode_over(core, artifact, id, parent, &sealing).unwrap();
        FakeDriver::mark_diff(Path::new(&checkpoint.directory));
    }

    /// A `SIGKILL` of the control process and its restart.
    pub fn restart(&mut self) {
        self.crash();
        self.boot();
    }

    /// The room a boot of the test template is charged.
    pub fn charge_of_boot(&self) -> agentrun_launch::Charge {
        self.settings
            .charge_policy
            .running(&agentrun_launch::SandboxDemand {
                vcpus: 2,
                memory_mib: 2_048,
                disk_mib: 1_024,
                scratch_mib: 0,
                native_network: false,
            })
            .unwrap()
    }

    /// A create of a boot of the test template.
    pub fn boot_request(&self, sandbox: SandboxId) -> CreateRequest {
        CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: Some(self.identity.instance),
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

    /// A create of a resizable boot: 1 to 4 vCPUs and 2 to 4 GiB, at 1 vCPU and 2 GiB.
    pub fn resizable_request(&self, sandbox: SandboxId) -> CreateRequest {
        let mut request = self.boot_request(sandbox);
        request.size = Some(Size::new(1, 2_048).unwrap());
        request.vcpus_resize = Some(VcpusResize::new(4).unwrap());
        request.mem_resize = Some(MemResize::new(MemResizeMode::GrowAndShrink, 4_096).unwrap());
        request
    }

    /// Creates a running sandbox.
    pub fn create(&self) -> SandboxId {
        let sandbox = sandbox();
        self.engine().create(self.boot_request(sandbox)).unwrap();
        sandbox
    }

    /// A checkpoint published to the fake origin from a snapshot of a sandbox of this node,
    /// under an artifact the node has never held.
    pub fn publish_remote(&self) -> crate::RemoteCheckpoint {
        self.publish_remote_of(self.create())
    }

    /// [`FakeNode::publish_remote`] of a checkpoint of the running sandbox `source`.
    pub fn publish_remote_of(&self, source: SandboxId) -> crate::RemoteCheckpoint {
        let engine = self.engine();
        let artifact = engine
            .snapshot(
                source,
                crate::SnapshotRequest {
                    mutation: mutation(),
                    hook_timeout_ms: None,
                },
            )
            .unwrap()
            .artifact_id;
        let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
        let origin = self.dir.path().join("origin").join(artifact.to_string());
        fs::create_dir_all(&origin).unwrap();
        // Their holes stay holes: a dense copy writes the guest's whole memory and disk.
        let copy = agentrun_block_sys::ExtentCopy::new();
        for entry in fs::read_dir(&record.directory).unwrap().flatten() {
            copy.copy_to(&entry.path(), &origin.join(entry.file_name()))
                .unwrap();
        }
        let files = self.remote.publish_dir(&origin, &artifact.to_string());
        crate::RemoteCheckpoint {
            artifact_id: agentrun_identity::ArtifactId::new_v7(false, tenant()),
            source_sandbox: source,
            files,
            template: record.template,
            boot_shape: record.boot_shape,
            size: record.size,
            disk_mib: record.disk_mib,
            before_checkpoint: record.before_checkpoint,
            after_restore: record.after_restore,
            agent_wire: record.agent_wire,
            cpu_template: record.cpu_template,
            memory_base: record.memory_base,
            carried: Vec::new(),
            manifest_file: None,
            served: None,
            holes: Vec::new(),
            toolkits: record.toolkits,
            image_reads: None,
            holds: Some((
                agentrun_identity::ObjectDigest::of_bytes(b"remote manifest"),
                vec![agentrun_identity::ObjectDigest::of_bytes(b"remote object")],
            )),
        }
    }

    /// A checkpoint published with its template disk stored as a chain, not as a file of the
    /// closure: the checkpoint, the disk, the bytes the disk shows, and its drive.
    pub fn publish_remote_chain(
        &self,
        base: bool,
    ) -> (crate::RemoteCheckpoint, crate::RemoteDisk, Vec<u8>, u32) {
        let mut remote = self.publish_remote();
        let (drive, size) = self.template_drive();
        remote
            .files
            .retain(|file| file.name != agentrun_chains::names::image_name(drive));
        let (disk, shown) = self.publish_chain(size, drive, base);
        (remote, disk, shown, drive)
    }

    /// A disk chain of `size` bytes of two layers the layer codec wrote, its objects published to
    /// the fake origin: the base layer writes 64 KiB of `0x11` and a run of `0x22` that starts
    /// inside a block; the top writes `0x33` over the base and zeroes another piece of it. With
    /// `base`, the disk says that its lowest layer is a template's.
    /// Answers the disk and its first 2 MiB as the chain reads.
    pub fn publish_chain(&self, size: u64, drive: u32, base: bool) -> (crate::RemoteDisk, Vec<u8>) {
        use agentrun_artifact_format::{
            BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName,
            RootRole,
        };
        use agentrun_identity::ObjectDigest;
        use agentrun_layer_codec::{LayerEncoder, OpenLayer};

        const SHOWN: usize = 2 << 20;
        let mut shown = vec![0u8; SHOWN];
        let write = |shown: &mut Vec<u8>, at: usize, bytes: &[u8]| {
            shown[at..at + bytes.len()].copy_from_slice(bytes);
        };
        let mut lower = LayerEncoder::new(Vec::new(), size).unwrap();
        let ones = vec![0x11u8; 64 << 10];
        lower.data(0, &ones).unwrap();
        write(&mut shown, 0, &ones);
        let twos = vec![0x22u8; 3_584];
        lower.data((1 << 20) + 512, &twos).unwrap();
        write(&mut shown, (1 << 20) + 512, &twos);
        let lower = lower.finish().unwrap().0;
        let mut upper = LayerEncoder::new(Vec::new(), size).unwrap();
        let threes = vec![0x33u8; 4_096];
        upper.data(8_192, &threes).unwrap();
        write(&mut shown, 8_192, &threes);
        upper.zero(32 << 10, 4_096).unwrap();
        write(&mut shown, 32 << 10, &[0u8; 4_096]);
        let upper = upper.finish().unwrap().0;

        let objects = self.dir.path().join("origin-objects");
        fs::create_dir_all(&objects).unwrap();
        let publish = |name: &str, bytes: &[u8]| -> String {
            let path = objects.join(format!("{}-{name}", Uuid::now_v7()));
            fs::write(&path, bytes).unwrap();
            let digest = ObjectName::Content(ObjectDigest::of_bytes(bytes)).to_string();
            self.remote.objects.lock().insert(digest.clone(), path);
            digest
        };
        let mut lowers = Vec::new();
        for (name, bytes) in [("lower", &lower), ("upper", &upper)] {
            publish(name, bytes);
            let open = OpenLayer::open(bytes.clone()).unwrap();
            lowers.push(DiskLayer {
                media_type: "application/vnd.oci.image.layer.v1.tar".to_owned(),
                name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
                encoded_size: bytes.len() as u64,
                payload: Extent {
                    offset: 0,
                    length: bytes.len() as u64,
                },
                layer_size: bytes.len() as u64,
                index: open.lsmt().index(),
                index_entries: open.lsmt().index_entries(),
            });
        }
        let document = DiskChainDocument {
            minimum_reader_major: 2,
            subject: ObjectDigest::of_bytes(b"image"),
            logical_block_size: 4_096,
            virtual_size: size,
            filesystem: FilesystemProfile::Ext4 {
                block_size: 4_096,
                incompat_features: 0x2c2,
                ro_compat_features: 0x46b,
            },
            root: RootRole::Disk,
            bootstrap: vec![BootstrapExtent {
                object: lowers[0].name,
                extent: Extent {
                    offset: 0,
                    length: 4,
                },
                bytes: None,
            }],
            lowers,
            writable_upper_alignment: 4_096,
            max_layer_depth: 16,
            producer: "agentrun test".to_owned(),
            prefetch: Vec::new(),
        };
        let base = base.then(|| crate::ChainBase::of(&document, 1).unwrap());
        let disk = crate::RemoteDisk {
            drive,
            document: document.freeze().unwrap().bytes().to_vec(),
            base,
        };
        (disk, shown)
    }

    /// Gives the node's first data directory the most snapshots, so that what comes to the node
    /// finds its home in its second one, `data-2` in the first; answers the second. The node's
    /// settings name both ([`two_data_dirs`]).
    pub fn home_in_the_second(&self) -> PathBuf {
        let first = self.settings.data_dir.clone();
        let second = first.join("data-2");
        assert!(self.settings.data_dirs.contains(&second));
        for dir in [&first, &second] {
            self.disk.set_at(dir, 100_000);
        }
        self.engine().observe_disk_pressure();
        let old = first.join("snapshots").join("old");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("memory"), vec![1u8; 4 << 20]).unwrap();
        second
    }

    /// Has the node hold decoded, as a pull of its template would leave it, the image that the
    /// lowest layer of `disk` is, which `disk` names no more; answers the image's file. `disk` is
    /// one of [`FakeNode::publish_chain`] with its base.
    pub fn hold_template_of(&self, disk: &mut crate::RemoteDisk) -> PathBuf {
        let base = disk.base.take().unwrap();
        let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
        let mut lowest = document.document().clone();
        lowest.lowers.truncate(base.layers as usize);
        let path = crate::subsystems::chain_documents::decoded_image(
            &self.settings.data_dir,
            base.image.as_bytes(),
        );
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let objects = self.remote.objects.lock();
        let layers: Vec<PathBuf> = (lowest.lowers.iter())
            .map(|layer| objects[&layer.name.to_string()].clone())
            .collect();
        crate::entry::decode_chain(&lowest, &layers, &path).unwrap();
        path
    }

    /// The pull of a template the node does not hold, `reference`, published to `origin` with
    /// its disk as `disk`.
    pub fn template_pull(
        &self,
        reference: &str,
        origin: &str,
        disk: crate::TemplateDisk,
    ) -> crate::TemplatePull {
        crate::TemplatePull {
            origin: origin.to_owned(),
            source: "sha256:manifest".to_owned(),
            template: ResolvedTemplate {
                reference: reference.to_owned(),
                identity: Some(serde_json::json!({ "root": reference })),
                spec: sdk_spec(&self.dir.path().display().to_string()),
                disk_mib: 1_024,
                kernel: None,
                boot_args: "console=off".to_owned(),
                hooks: TemplateHooks::default(),
                agent_wire: 1,
                network_adapter_profile_version: 1,
            },
            disk,
            images: Vec::new(),
            pool: Vec::new(),
            copies: std::collections::BTreeMap::new(),
        }
    }

    /// A create of a boot of `reference`.
    pub fn template_request(&self, sandbox: SandboxId, reference: &str) -> CreateRequest {
        let mut request = self.boot_request(sandbox);
        request.source = StartSource::Template {
            reference: reference.to_owned(),
        };
        request
    }

    /// A create of a restore of the remote checkpoint `remote`.
    pub fn remote_request(&self, id: SandboxId, remote: &crate::RemoteCheckpoint) -> CreateRequest {
        let mut request = self.boot_request(id);
        request.source = StartSource::Checkpoint {
            artifact_id: remote.artifact_id,
        };
        request
    }

    /// The template disk's drive and size in the test template's VM.
    pub fn template_drive(&self) -> (u32, u64) {
        let spec = linux_spec(&self.dir.path().display().to_string()).unwrap();
        let description = VmDescription::new(spec).unwrap();
        let slot = description
            .layout()
            .drives()
            .iter()
            .find(|slot| slot.role == agentrun_vmm_ir::DriveRole::TemplateDisk)
            .unwrap()
            .clone();
        (u32::try_from(slot.index).unwrap(), slot.size_bytes)
    }

    /// The chain directory the local assembly laid the run of `sandbox` out in.
    pub fn run_dir_of(&self, sandbox: SandboxId) -> PathBuf {
        let generation = self.engine().get(sandbox).unwrap().generation();
        self.local.as_ref().unwrap().run_dir(sandbox, generation)
    }

    /// Restores a sandbox of a checkpoint published from this node whose template disk the
    /// remote process serves, from a chain the fake origin holds ([`FakeNode::publish_chain`]),
    /// on a node built by [`FakeNode::served`]. Answers the sandbox, the drive and the chain's
    /// document.
    pub fn restore_served_root(&self) -> (SandboxId, u32, Vec<u8>) {
        let mut remote = self.publish_remote();
        let (drive, size) = self.template_drive();
        let image = agentrun_chains::names::image_name(drive);
        remote.files.retain(|file| file.name != image);
        let (disk, _) = self.publish_chain(size, drive, false);
        remote.served = Some(crate::subsystems::ServedClosure {
            source: "sha256:0123".to_owned(),
            artifact: None,
            grants: Vec::new(),
            memory: None,
            disks: Vec::new(),
            images: Vec::new(),
            image_reads: None,
        });
        let id = sandbox();
        let document = disk.document.clone();
        self.engine()
            .create_from_published(self.remote_request(id, &remote), remote, vec![disk])
            .unwrap();
        // The run's root stands on the served device.
        let writer = self
            .run_dir_of(id)
            .join(agentrun_chains::names::writer_name(drive));
        let header = fs::read(writer).unwrap();
        let header = agentrun_cow::DeltaHeader::decode(&header[..4096]).unwrap();
        assert_eq!(
            header.parent_kind,
            agentrun_cow::delta::ParentKind::DeviceDescriptor
        );
        (id, drive, document)
    }

    /// Creates a running resizable sandbox.
    pub fn create_resizable(&self) -> SandboxId {
        let sandbox = sandbox();
        self.engine()
            .create(self.resizable_request(sandbox))
            .unwrap();
        sandbox
    }
}

/// A plane's failure that is the host's and says no more than `reason`.
pub fn host_failure(reason: &str) -> BoxError {
    BoxError::new(crate::EngineError::ambiguous(reason))
}

/// A live mount provider whose servers are ports of the node's loopback.
#[derive(Debug, Default)]
pub struct FakeLiveProvider {
    /// Set to a node's, it takes the steps of its servers too.
    pub journal: std::sync::OnceLock<Journal>,
    ports: AtomicU64,
    /// The sessions whose server runs.
    pub serving: Mutex<std::collections::BTreeSet<agentrun_identity::MountSessionId>>,
    /// What the next acquires fail with, first first.
    pub failures: Mutex<VecDeque<BoxError>>,
    /// The changes its servers' stores lack after a flush.
    pub owed: AtomicU64,
    /// The flushes asked.
    pub flushes: AtomicU64,
    /// No server ends: its store does not take what it holds.
    pub kept_from_ending: std::sync::atomic::AtomicBool,
}

impl FakeLiveProvider {
    fn note(&self, step: &'static str) {
        if let Some(journal) = self.journal.get() {
            journal.push(step);
        }
    }
}

impl agentrun_mounts::Provider for FakeLiveProvider {
    fn acquire(
        &self,
        request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, BoxError> {
        self.note("server: start");
        if let Some(error) = self.failures.lock().pop_front() {
            return Err(error);
        }
        self.serving.lock().insert(request.session.id.clone());
        let port = 20_000 + self.ports.fetch_add(1, Ordering::SeqCst);
        Ok(agentrun_mounts::Endpoint::NfsServer {
            port: u16::try_from(port).unwrap(),
        })
    }

    fn disposition(
        &self,
        session: &agentrun_mounts::SessionRecord,
    ) -> Result<agentrun_mounts::provider::AcquireDisposition, BoxError> {
        Ok(match &session.endpoint {
            Some(endpoint) => {
                agentrun_mounts::provider::AcquireDisposition::Applied(endpoint.clone())
            }
            None => agentrun_mounts::provider::AcquireDisposition::NotApplied,
        })
    }

    fn probe(
        &self,
        session: &agentrun_mounts::SessionRecord,
    ) -> Result<agentrun_mounts::provider::Health, BoxError> {
        Ok(if self.serving.lock().contains(&session.id) {
            agentrun_mounts::provider::Health::Healthy
        } else {
            agentrun_mounts::provider::Health::Missing
        })
    }

    fn reacquire(
        &self,
        request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, BoxError> {
        self.acquire(request)
    }

    fn flush(
        &self,
        _session: &agentrun_mounts::SessionRecord,
        _deadline: Instant,
    ) -> Result<u64, BoxError> {
        self.note("server: flush");
        self.flushes.fetch_add(1, Ordering::SeqCst);
        Ok(self.owed.load(Ordering::SeqCst))
    }

    fn release(
        &self,
        session: &agentrun_mounts::SessionRecord,
        _deadline: Instant,
    ) -> Result<agentrun_mounts::provider::Release, BoxError> {
        if self.kept_from_ending.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the store does not answer",
            )));
        }
        self.serving.lock().remove(&session.id);
        self.note("server: stop");
        Ok(agentrun_mounts::provider::Release::Done)
    }
}

#[derive(Debug)]
struct NoFormat;

impl agentrun_mounts::scratch::BaseFormatter for NoFormat {
    fn format(
        &self,
        _fs: agentrun_mounts::declaration::ScratchFs,
        _file: &Path,
    ) -> Result<(), String> {
        Ok(())
    }
}

/// The live mount provider every test names.
pub const LIVE_PROVIDER: &str = "s3";

/// A mount plane over an in-memory ledger whose live provider `s3` serves at most `max` mounts.
pub fn live_mounts(dir: &Path, max: u32) -> Arc<crate::subsystems::PlaneMounts> {
    live_mounts_of(dir, max, Arc::new(FakeLiveProvider::default()))
}

/// [`live_mounts`] whose live provider is `provider`.
pub fn live_mounts_of(
    dir: &Path,
    max: u32,
    provider: Arc<FakeLiveProvider>,
) -> Arc<crate::subsystems::PlaneMounts> {
    let host = |name: &str| HostPath::from_path(&dir.join(name)).unwrap();
    let providers = agentrun_mounts::Providers::new(Arc::new(agentrun_mounts::ScratchBases::new(
        host("scratch-bases"),
        Arc::new(NoFormat),
    )))
    .with_live(
        agentrun_domain::ProviderName::parse(LIVE_PROVIDER).unwrap(),
        agentrun_mounts::LiveProviderSpec {
            driver: "s3".to_owned(),
            max_mounts: max,
            node_local: false,
        },
        provider,
    );
    // Live mounts are served over the native network, which the node's backend runs.
    let mut matrix = CapabilityMatrix::simulated();
    matrix.backend = agentrun_vmm_ir::Backend::Firecracker;
    let plane = agentrun_mounts::MountPlane::new(
        Arc::new(agentrun_mounts::MemoryLedger::new()),
        providers,
        agentrun_mounts::credential::Credentials::new(None),
        Arc::new(agentrun_mounts::scratch::SparseDeltas),
        matrix,
        agentrun_mounts::PlaneSettings::new(host("scratch-deltas"), 1 << 40),
    );
    Arc::new(crate::subsystems::PlaneMounts::new(Arc::new(plane)))
}

/// An exporter that serves every directory session at one socket.
#[derive(Debug)]
pub struct OneSocket(pub HostPath);

impl agentrun_mounts::Provider for OneSocket {
    fn acquire(
        &self,
        _request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, BoxError> {
        Ok(agentrun_mounts::Endpoint::Socket {
            path: self.0.clone(),
        })
    }

    fn disposition(
        &self,
        _session: &agentrun_mounts::SessionRecord,
    ) -> Result<agentrun_mounts::provider::AcquireDisposition, BoxError> {
        Ok(agentrun_mounts::provider::AcquireDisposition::Applied(
            agentrun_mounts::Endpoint::Socket {
                path: self.0.clone(),
            },
        ))
    }

    fn probe(
        &self,
        _session: &agentrun_mounts::SessionRecord,
    ) -> Result<agentrun_mounts::provider::Health, BoxError> {
        Ok(agentrun_mounts::provider::Health::Healthy)
    }

    fn reacquire(
        &self,
        request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, BoxError> {
        self.acquire(request)
    }

    fn release(
        &self,
        _session: &agentrun_mounts::SessionRecord,
        _deadline: Instant,
    ) -> Result<agentrun_mounts::provider::Release, BoxError> {
        Ok(agentrun_mounts::provider::Release::Done)
    }
}

/// A mount plane of a backend that hotplugs vhost-user-fs (Cloud Hypervisor's matrix), whose
/// exporter serves every directory at `<dir>/fs.sock` (a file, which the node observes).
pub fn filesystem_mounts(dir: &Path) -> Arc<crate::subsystems::PlaneMounts> {
    let host = |name: &str| HostPath::from_path(&dir.join(name)).unwrap();
    fs::write(dir.join("fs.sock"), b"").unwrap();
    let mut settings = agentrun_mounts::PlaneSettings::new(host("scratch-deltas"), 1 << 40);
    settings.host_paths = vec![host("shared")];
    let plane = agentrun_mounts::MountPlane::new(
        Arc::new(agentrun_mounts::MemoryLedger::new()),
        agentrun_mounts::Providers::new(Arc::new(agentrun_mounts::ScratchBases::new(
            host("scratch-bases"),
            Arc::new(NoFormat),
        )))
        .with_exporter(Arc::new(OneSocket(host("fs.sock")))),
        agentrun_mounts::credential::Credentials::new(None),
        Arc::new(agentrun_mounts::scratch::SparseDeltas),
        CapabilityMatrix::cloud_hypervisor(),
        settings,
    );
    plane.reconcile(&|_| false).unwrap();
    Arc::new(crate::subsystems::PlaneMounts::new(Arc::new(plane)))
}

/// A live filesystem `work` at `/workspace`: the host directory `<dir>/shared`.
pub fn shared_directory(dir: &Path) -> agentrun_mounts::Declaration {
    let shared = dir.join("shared");
    fs::create_dir_all(&shared).unwrap();
    agentrun_mounts::Declaration::new(agentrun_mounts::DeclarationFields {
        name: agentrun_mounts::MountName::parse("work").unwrap(),
        guest_path: agentrun_domain::GuestPath::parse("/workspace").unwrap(),
        source: agentrun_mounts::Source::HostDirectory(
            agentrun_mounts::declaration::HostDirectory {
                path: HostPath::from_path(&shared).unwrap(),
                access: agentrun_domain::MountAccess::Exclusive,
            },
        ),
        snapshot_policy: agentrun_mounts::declaration::SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

/// A scratch disk of one GiB at `/<name>`.
pub fn scratch_disk(name: &str) -> agentrun_mounts::Declaration {
    use agentrun_mounts::declaration::{ScratchFs, ScratchSpec, SnapshotPolicy};
    agentrun_mounts::Declaration::new(agentrun_mounts::DeclarationFields {
        name: agentrun_mounts::MountName::parse(name).unwrap(),
        guest_path: agentrun_domain::GuestPath::parse(&format!("/{name}")).unwrap(),
        source: agentrun_mounts::Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes: 1 << 30,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

/// A live mount `name` at `path` of the volume `volume` of provider `s3`.
pub fn live_mount(name: &str, path: &str, volume: &str) -> agentrun_mounts::Declaration {
    live_mount_of(name, path, volume, None)
}

/// [`live_mount`] whose credential is `secret`.
pub fn live_mount_with_secret(
    name: &str,
    path: &str,
    volume: &str,
    secret: &str,
) -> agentrun_mounts::Declaration {
    let secret = agentrun_mounts::declaration::SecretRef::parse(secret).unwrap();
    live_mount_of(name, path, volume, Some(secret))
}

fn live_mount_of(
    name: &str,
    path: &str,
    volume: &str,
    secret_ref: Option<agentrun_mounts::declaration::SecretRef>,
) -> agentrun_mounts::Declaration {
    agentrun_mounts::Declaration::new(agentrun_mounts::DeclarationFields {
        name: agentrun_mounts::MountName::parse(name).unwrap(),
        guest_path: agentrun_domain::GuestPath::parse(path).unwrap(),
        source: agentrun_mounts::Source::Provider(agentrun_mounts::declaration::ProviderMount {
            provider: agentrun_domain::ProviderName::parse(LIVE_PROVIDER).unwrap(),
            volume: agentrun_domain::Volume::parse(volume).unwrap(),
            subpath: None,
            secret_ref,
            access: agentrun_domain::MountAccess::SharedWrite,
        }),
        snapshot_policy: agentrun_mounts::declaration::SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

/// A start's options of live mounts `mounts` and no network.
pub fn mounted(mounts: Vec<agentrun_mounts::Declaration>) -> crate::StartOptions {
    crate::StartOptions {
        mounts: crate::subsystems::LiveMounts {
            mounts,
            live_fs: None,
            hold_budget_ms: None,
        },
        ..crate::StartOptions::default()
    }
}

/// A start's options of the network `digest` and no mount.
pub fn networked(digest: &str) -> crate::StartOptions {
    crate::StartOptions {
        network: Some(crate::NetworkBinding {
            policy_digest: digest.to_owned(),
            stated: None,
        }),
        ..crate::StartOptions::default()
    }
}

/// The fake control store's archive calls: each answers the next scripted answer (a transport
/// error where `None`), else `committed`.
#[derive(Debug, Default)]
pub struct FakeArchives {
    /// The next answers, first first.
    pub answers: Mutex<Vec<Option<crate::subsystems::ArchiveAnswer>>>,
    /// Every commit asked.
    pub commits: Mutex<Vec<crate::subsystems::ArchiveAttempt>>,
    /// Every abandon asked.
    pub abandons: Mutex<Vec<crate::subsystems::ArchiveAttempt>>,
    /// Every failure of an archive that arrived: the sandbox and the reason.
    pub failures: Mutex<Vec<(SandboxId, String)>>,
    /// What becomes of the next failures told; every other one is taken.
    pub failure_answers: Mutex<VecDeque<Heard>>,
    /// The node reaches no control store: a standalone node.
    pub unavailable: std::sync::atomic::AtomicBool,
    /// Every handoff failure that arrived.
    pub handoff_failures: Mutex<Vec<(SandboxId, crate::HandoffFailure)>>,
    /// Every replica round committed.
    pub rounds: Mutex<Vec<crate::subsystems::ReplicaRound>>,
    /// The next replica answers; `None` is no answer.
    pub replica_answers: Mutex<Vec<Option<crate::subsystems::ReplicaAnswer>>>,
    /// Every release sent.
    pub releases: Mutex<Vec<(SandboxId, u64)>>,
    /// Every ended run told of.
    pub ends: Mutex<Vec<crate::subsystems::EndedRun>>,
    /// The next answers to those; `None` is no answer, and `true` follows the last one.
    pub end_answers: Mutex<Vec<Option<bool>>>,
    /// Whether the store still names the kept copy asked about; `None` is no answer.
    pub copies_needed: Mutex<Option<bool>>,
    /// Called with each commit and each handoff's commit before it answers, on the thread that
    /// sent it.
    pub on_commit: Mutex<Option<OnCommit>>,
    /// Called with each replica commit's sandbox before it answers, on the thread that sent it.
    pub on_replica_commit: Mutex<Option<OnReplicaCommit>>,
    /// Each commit takes this long by this clock before it answers, as a call that runs to its
    /// timeout does.
    pub slow: Mutex<Option<(ManualClock, i64)>>,
    /// The node states a peer endpoint: a handoff's closure reaches its target over the peers.
    pub peers: std::sync::atomic::AtomicBool,
    /// Every round relayed.
    pub handoff_rounds: Mutex<Vec<crate::subsystems::HandoffRound>>,
    /// The next round relays fail: the target did not take them.
    pub round_refusals: std::sync::atomic::AtomicU32,
    /// Every round relayed fails after this long: the target was still at work on it.
    pub round_lasts: Mutex<Option<std::time::Duration>>,
}

/// What becomes of a failure told to a [`FakeArchives`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The cell cannot take it now.
    Refused,
    /// It arrived, and the answer did not.
    AnswerLost,
    /// The cell has an answer, and is not done with it.
    NotYet,
}

fn unanswered(what: &str) -> BoxError {
    BoxError::new(crate::EngineError::RemoteRefused {
        what: what.to_owned(),
        reason: "the control store did not answer".to_owned(),
        retryable: true,
        location: snafu::location!(),
    })
}

/// What a [`FakeArchives`] calls with each commit.
#[derive(Clone)]
pub struct OnCommit(pub Arc<dyn Fn(&crate::subsystems::ArchiveAttempt) + Send + Sync>);

impl std::fmt::Debug for OnCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OnCommit")
    }
}

/// What a [`FakeArchives`] calls with each replica commit.
#[derive(Clone)]
pub struct OnReplicaCommit(pub Arc<dyn Fn(SandboxId) + Send + Sync>);

impl std::fmt::Debug for OnReplicaCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OnReplicaCommit")
    }
}

impl FakeArchives {
    fn call_on_commit(&self, attempt: &crate::subsystems::ArchiveAttempt) {
        // Called with the lock let go: a call may wait while others arrive.
        let call = self.on_commit.lock().clone();
        if let Some(call) = call {
            (call.0)(attempt);
        }
    }

    fn answer(&self) -> Result<crate::subsystems::ArchiveAnswer, BoxError> {
        let mut answers = self.answers.lock();
        if answers.is_empty() {
            return Ok(crate::subsystems::ArchiveAnswer::Committed);
        }
        answers.remove(0).ok_or_else(|| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "an archive call".to_owned(),
                reason: "the control store did not answer".to_owned(),
                retryable: true,
                location: snafu::location!(),
            })
        })
    }
}

impl crate::subsystems::ArchiveAuthority for FakeArchives {
    fn available(&self) -> bool {
        !self.unavailable.load(Ordering::SeqCst)
    }

    fn commit(
        &self,
        attempt: &crate::subsystems::ArchiveAttempt,
    ) -> Result<crate::subsystems::ArchiveAnswer, BoxError> {
        self.commits.lock().push(attempt.clone());
        self.call_on_commit(attempt);
        if let Some((clock, ms)) = self.slow.lock().as_ref() {
            clock.advance(*ms);
        }
        self.answer()
    }

    fn abandon(
        &self,
        attempt: &crate::subsystems::ArchiveAttempt,
    ) -> Result<crate::subsystems::ArchiveAnswer, BoxError> {
        self.abandons.lock().push(attempt.clone());
        self.answer()
    }

    fn fail(&self, failed: &crate::subsystems::FailedCommit) -> Result<bool, BoxError> {
        let answer = match self.failure_answers.lock().pop_front() {
            Some(Heard::Refused) => return Err(unanswered("a failed commit")),
            Some(Heard::AnswerLost) => Err(unanswered("a failed commit")),
            Some(Heard::NotYet) => return Ok(false),
            None => Ok(true),
        };
        let sandbox = failed.sandbox;
        match failed.outcome {
            None => self.failures.lock().push((sandbox, failed.reason.clone())),
            Some(outcome) => {
                let reason = failed.reason.clone().leak();
                let failure = crate::HandoffFailure { reason, outcome };
                self.handoff_failures.lock().push((sandbox, failure));
            }
        }
        answer
    }

    fn handoff(
        &self,
        attempt: &crate::subsystems::ArchiveAttempt,
    ) -> Result<crate::subsystems::ArchiveAnswer, BoxError> {
        self.commits.lock().push(attempt.clone());
        self.call_on_commit(attempt);
        self.answer()
    }

    fn handoffs_to_peers(&self) -> bool {
        self.peers.load(Ordering::SeqCst)
    }

    fn handoff_round(
        &self,
        round: &crate::subsystems::HandoffRound,
    ) -> Result<crate::subsystems::RoundFetched, BoxError> {
        self.handoff_rounds.lock().push(*round);
        let refused = self
            .round_refusals
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        let lasts = *self.round_lasts.lock();
        if let Some(lasts) = lasts {
            std::thread::sleep(lasts);
        }
        if refused || lasts.is_some() {
            return Err(BoxError::new(crate::EngineError::RemoteRefused {
                what: "a round's fetch".to_owned(),
                reason: "the target refused the round".to_owned(),
                retryable: false,
                location: snafu::location!(),
            }));
        }
        Ok(crate::subsystems::RoundFetched {
            objects: 3,
            bytes: 4096,
            fetched_bytes: 4096,
        })
    }

    fn copy_needed(&self, _: SandboxId, _: ArtifactId) -> Result<bool, BoxError> {
        self.copies_needed.lock().ok_or_else(|| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "a kept copy".to_owned(),
                reason: "the control plane did not answer".to_owned(),
                retryable: true,
                location: snafu::location!(),
            })
        })
    }

    fn run_ended(&self, run: &crate::subsystems::EndedRun) -> Result<bool, BoxError> {
        self.ends.lock().push(run.clone());
        let mut answers = self.end_answers.lock();
        if answers.is_empty() {
            return Ok(true);
        }
        answers.remove(0).ok_or_else(|| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "an ended run".to_owned(),
                reason: "the control plane did not answer".to_owned(),
                retryable: true,
                location: snafu::location!(),
            })
        })
    }

    fn replica_commit(
        &self,
        round: &crate::subsystems::ReplicaRound,
    ) -> Result<crate::subsystems::ReplicaAnswer, BoxError> {
        self.rounds.lock().push(round.clone());
        let call = self.on_replica_commit.lock().clone();
        if let Some(call) = call {
            (call.0)(round.sandbox);
        }
        let mut answers = self.replica_answers.lock();
        if answers.is_empty() {
            return Ok(crate::subsystems::ReplicaAnswer::Committed);
        }
        answers.remove(0).ok_or_else(|| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "a replica commit".to_owned(),
                reason: "the control store did not answer".to_owned(),
                retryable: true,
                location: snafu::location!(),
            })
        })
    }

    fn replica_release(&self, sandbox: SandboxId, tenancy: u64) -> Result<bool, BoxError> {
        self.releases.lock().push((sandbox, tenancy));
        Ok(true)
    }
}

/// What a perf line's subscriber writes, read back by the test.
#[derive(Clone, Debug, Default)]
pub struct PerfCapture(Arc<Mutex<Vec<u8>>>);

impl PerfCapture {
    /// What was logged so far.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock()).into_owned()
    }
}

/// One write of a [`PerfCapture`].
pub struct PerfWrite(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for PerfWrite {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for PerfCapture {
    type Writer = PerfWrite;

    fn make_writer(&'a self) -> Self::Writer {
        PerfWrite(Arc::clone(&self.0))
    }
}

/// The perf line of `operation` that `work` logs with `perf=debug` on. The work runs up to three
/// times: another test's thread may register the line's callsite first, with no subscriber of
/// its own interested.
pub fn perf_line(operation: &str, mut work: impl FnMut()) -> String {
    let wanted = format!("operation=\"{operation}\"");
    for _ in 0..3 {
        let capture = PerfCapture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter("perf=debug")
            .with_writer(capture.clone())
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            work();
        });
        let text = String::from_utf8_lossy(&capture.0.lock()).into_owned();
        if let Some(line) = text
            .lines()
            .find(|line| line.contains("timed parts") && line.contains(&wanted))
        {
            return line.to_owned();
        }
    }
    panic!("no perf line of {operation} was logged");
}

/// A field of a perf line, `name=value`.
pub fn perf_field(line: &str, name: &str) -> Option<String> {
    let start = line.find(&format!(" {name}="))? + name.len() + 2;
    let rest = &line[start..];
    let end = rest.find(' ').unwrap_or(rest.len());
    Some(rest[..end].trim_matches('"').to_owned())
}

/// The phases of a perf line's parts, in order.
pub fn perf_parts(line: &str) -> Vec<String> {
    let Some(start) = line.find(" parts=") else {
        return Vec::new();
    };
    line[start + " parts=".len()..]
        .split_whitespace()
        .filter_map(|part| part.split_once('=').map(|(phase, _)| phase.to_owned()))
        .collect()
}
