//! The driver interface every backend implements.
//!
//! `create`, `restore` and `adopt` return a VM handle that cannot be copied; `checkpoint` and
//! `kill` consume it, so a released VM cannot be addressed again, and give it back where the VM
//! may still exist. Every call with an external side effect takes the operation ID of its journal
//! entry. A failure carries a disposition ([`DriverError::disposition`]).
//!
//! The calls block: the node runs each on a thread of its lane's place.
//!
//! An optional operation has a default: one with an effect refuses `unsupported` (`not_applied`);
//! one that answers a fact answers "not done" (none, an empty list, false).
//! `restore_format_key`, `cpu_templates` and `discover` have no default.

use std::fmt;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_domain::{BootShape, SandboxLimits, Size};
use agentrun_error::Disposition;
use agentrun_identity::{BackendId, ObjectDigest, OperationId};
use agentrun_vmm_ir::{
    CapabilityMatrix, FsAttachment, GuestRuntime, HostPath, JailShape, OwnerClaim,
    RestoreFormatKey, RestoreMode, VmDescription,
};

use crate::cpu_template::{CpuTemplateCatalog, CpuTemplateSet};
use crate::discovery::{AdoptionExpectation, DiscoveredVm, Discovery};
use crate::endpoint::{BorrowedEndpoint, NetworkAttachment};
use crate::error::{DriverError, Result};
use crate::exit::{ExitStatus, ExitWatch};

/// A VM handle. It cannot be copied or cloned.
pub trait Vm: Send + Sync + fmt::Debug {
    /// The VM's backend ID: its run directory and cgroup leaf.
    fn backend_id(&self) -> BackendId;

    /// The VMM's process ID.
    fn pid(&self) -> u32;
}

/// A handle given back with a failure, wherever the VM may still exist: a `kill` whose process
/// survived, a `checkpoint` whose `SIGKILL` could not be sent.
pub struct HandleBack<V> {
    /// The handle; none where the VM is gone.
    pub vm: Option<V>,
    pub error: DriverError,
}

impl<V> HandleBack<V> {
    /// A failure that gives the handle back.
    pub fn keep(vm: V, error: DriverError) -> Self {
        HandleBack {
            vm: Some(vm),
            error,
        }
    }

    /// A failure after which no VM remains to address.
    pub fn lost(error: DriverError) -> Self {
        HandleBack { vm: None, error }
    }

    /// The failure's disposition.
    pub fn disposition(&self) -> Disposition {
        self.error.disposition()
    }
}

impl<V: fmt::Debug> fmt::Debug for HandleBack<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HandleBack")
            .field("vm", &self.vm)
            .field("error", &self.error)
            .finish()
    }
}

/// What every start (a create or a restore) gives the driver.
#[derive(Debug)]
pub struct StartRequest<'a> {
    pub description: &'a VmDescription,
    /// The signed owner claim the driver writes into the owner manifest.
    pub owner: &'a OwnerClaim,
    /// The template reference the VM starts from.
    pub template: &'a str,
    pub network_adapter_profile_version: u32,
    pub network: NetworkAttachment<'a>,
    /// Device nodes the VM opens (an immutable root base, a shared lower, a memory device).
    pub devices: Vec<BorrowedEndpoint<'a>>,
    /// The attempt's deadline.
    pub deadline: Instant,
    /// The process the start took before its disks were laid out
    /// ([`Driver::take_process`]); none spawns one now.
    pub process: Option<BackendId>,
    /// Where the driver adds the time of each of its steps; none times no step.
    pub steps: Option<&'a crate::StartSteps>,
}

/// A cold boot.
#[derive(Debug)]
pub struct CreateRequest<'a> {
    pub start: StartRequest<'a>,
    /// The guest kernel a kernel-booted guest boots.
    pub kernel: Option<&'a HostPath>,
    /// The node's base command line; the driver adds what the device layout fixes, then the
    /// words of [`boot_line`](Self::boot_line).
    pub boot_args: &'a str,
    /// What the line takes from the node after the layout's words: the sandbox class's reclaim
    /// age and the node's kernel features.
    pub boot_line: crate::BootLine,
}

/// Where a restore takes the guest's memory from.
#[derive(Debug)]
pub enum MemorySource<'a> {
    /// A local image, with the lineage of its layers' digests.
    LocalImage {
        path: &'a Path,
        lineage: &'a [ObjectDigest],
    },
    /// A memory device.
    Device { device: BorrowedEndpoint<'a> },
    /// The layers the node planned over a base, newest first, and their run table.
    Layers {
        base: &'a Path,
        layers: &'a [PathBuf],
        runs: Option<&'a Path>,
    },
    /// A pager, which serves each page the guest's memory lacks: the whole memory, and the file
    /// in the VM's directory that a writer of its pages stands on.
    Pager {
        pager: &'a dyn GuestPager,
        base: &'a Path,
    },
}

/// The process of a VMM, as its pager checks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PagedVmm {
    pub pid: u32,
    /// Its start time, in clock ticks since the host's boot.
    pub start_ticks: u64,
    /// The account it runs as.
    pub uid: u32,
}

/// The pager of one restore.
pub trait GuestPager: Sync + fmt::Debug {
    /// Tells the pager the VMM it is to serve, and waits until its socket listens; answers the
    /// socket's path, which the pager unlinks at the one connection it takes.
    fn arrive(
        &self,
        vmm: PagedVmm,
        deadline: Instant,
    ) -> std::result::Result<PathBuf, agentrun_error::BoxError>;

    /// Waits until the pager serves the faults of the VMM that connected: no vCPU runs before.
    fn armed(&self, deadline: Instant) -> std::result::Result<(), agentrun_error::BoxError>;
}

/// What a paged guest gave back, as its pager recorded it.
pub trait GuestDiscards: Sync + fmt::Debug {
    /// The image bytes the guest gave back since its restore, whether or not it wrote them since:
    /// page-aligned, sorted and disjoint. Asked while the guest is stopped.
    fn given_back(
        &self,
    ) -> std::result::Result<Vec<std::ops::Range<u64>>, agentrun_error::BoxError>;
}

/// A restore from a checkpoint.
#[derive(Debug)]
pub struct RestoreRequest<'a> {
    pub start: StartRequest<'a>,
    /// The checkpoint's directory.
    pub checkpoint: &'a Path,
    pub memory: MemorySource<'a>,
    pub mode: RestoreMode,
}

/// A range of a memory image a restored guest reads first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ByteRun {
    pub offset: u64,
    pub len: u64,
}

/// The three forms of a capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureForm {
    /// `snapshot`: the VM runs on, and each writable disk's delta is cut.
    Resumes,
    /// `checkpoint`: the VM's run ends with the capture. It stays paused until the caller made
    /// the checkpoint whole and ends it, or runs it again (`resume_held`), and each delta is
    /// sealed where it is.
    Ends,
    /// `checkpoint_held`: as `checkpoint`, of a VM that may run on after its checkpoint is
    /// recorded: of what it wrote since its rounds, where it has some.
    Held,
}

impl CaptureForm {
    /// The driver operation of the form.
    pub const fn operation(self) -> &'static str {
        match self {
            CaptureForm::Resumes => "snapshot",
            CaptureForm::Ends => "checkpoint",
            CaptureForm::Held => "checkpoint_held",
        }
    }

    /// Whether the guest runs after the capture answers.
    pub const fn guest_runs_after(self) -> bool {
        matches!(self, CaptureForm::Resumes)
    }

    /// What happens to each writable disk.
    pub const fn disks(self) -> DiskFate {
        match self {
            CaptureForm::Resumes => DiskFate::Cut,
            CaptureForm::Ends | CaptureForm::Held => DiskFate::SealedInPlace,
        }
    }
}

/// What a capture does to a writable disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiskFate {
    /// Its delta is cut: a new writer goes on.
    Cut,
    /// Its delta is sealed where it is.
    SealedInPlace,
}

/// How a capture writes the guest's memory (`memory_form`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryForm {
    /// Every page.
    Image,
    /// The pages written since the guest was paged in.
    Diff,
    /// A sealed layer over the base the VM was restored from.
    Layered,
}

/// What a capture asks.
#[derive(Clone, Copy, Debug)]
pub struct CaptureRequest<'a> {
    /// The checkpoint's directory, made empty by the node.
    pub dir: &'a Path,
    pub memory: MemoryForm,
    /// Where a paged guest's given-back pages are read: for its first capture alone, as a page
    /// given back and written before an earlier capture is that capture's.
    pub discards: Option<&'a dyn GuestDiscards>,
    pub deadline: Instant,
}

/// One file a capture wrote.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapturedFile {
    pub name: String,
    pub size_bytes: u64,
}

/// One writable disk at a capture.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapturedDisk {
    /// The drive's index in the device layout.
    pub drive: usize,
    pub fate: DiskFate,
}

/// A capture's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub form: CaptureForm,
    pub dir: PathBuf,
    pub files: Vec<CapturedFile>,
    pub memory: MemoryForm,
    pub memory_bytes: u64,
    pub disks: Vec<CapturedDisk>,
    /// The VM's description at the capture, its size included.
    pub description: VmDescription,
    /// The image bytes a layered guest gave back since its restore and did not write since,
    /// page-aligned, sorted and disjoint, where the driver read them; empty otherwise.
    pub given_back: Vec<std::ops::Range<u64>>,
    /// The checkpoint drops the scratch disks (the node's word, which no driver sets): the
    /// seal keeps no data of theirs, and a restore finds each fresh over its base.
    pub drops_scratch: bool,
}

/// A VM that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub status: ExitStatus,
    /// Whether the VMM had already exited when the call came.
    pub already_exited: bool,
}

/// A resize: the target size, the deadline, and the limits the request names.
#[derive(Clone, Copy, Debug)]
pub struct ResizeRequest {
    pub target: Size,
    pub deadline: Instant,
    pub limits: Option<SandboxLimits>,
}

/// What a resize reached: a shrink the guest cannot complete answers a larger size than asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resized {
    pub reached: Size,
}

/// A VM's shape and the size it runs at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VmShape {
    pub boot: BootShape,
    pub size: Size,
}

/// A round of the guest's written pages, copied while it runs.
#[derive(Clone, Copy, Debug)]
pub struct RoundRequest<'a> {
    pub dir: &'a Path,
    pub deadline: Instant,
}

/// What one round copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Round {
    /// The round's number, from 1.
    pub number: u32,
    pub pages: u64,
}

/// A root cut: the root's sealed delta and the writer that goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootCut {
    /// The root's index in the device layout.
    pub drive: u32,
    pub sealed: HostPath,
    pub writer: HostPath,
}

/// One disk of a cut of a running VM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskCutRequest {
    /// The drive's index in attach order.
    pub drive: usize,
    /// The name the sealed file gets in the VM's chain directory. The caller makes it of an ID
    /// that is never given twice: a sealed name stands for one content for ever, in every
    /// directory.
    pub sealed: String,
}

/// What a cut of a running disk stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CutBase {
    /// A raw file, by the name in the VM's chain directory that links it.
    File(HostPath),
    /// A read-only device, by its descriptor's name.
    Device(String),
}

/// One disk that was cut while its guest ran on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskCut {
    /// The drive's index in attach order.
    pub drive: usize,
    /// The sealed file: the head of the chain that holds every write the guest's requests had
    /// returned before the cut.
    pub sealed: HostPath,
    /// The writer that the drive serves from here.
    pub writer: HostPath,
    /// The disk's size.
    pub size_bytes: u64,
    /// What the chain stands on.
    pub base: CutBase,
    /// Whether the VMM's engine looks the names below its writer's parent up again at its next
    /// cut, so that a fold placed under those names frees the files it replaced.
    pub takes_folds: bool,
}

/// A balloon's target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BalloonRequest {
    pub target_mib: u64,
}

/// A shed of a booted guest's free pages, once its own reclaim ran: what a startup build asks
/// before its capture, so the checkpoint holds fewer pages.
#[derive(Clone, Copy, Debug)]
pub struct ShedRequest {
    /// When the shed gives up: past it, the shed ends what it started and answers `not_applied`.
    pub deadline: Instant,
}

/// A checkpoint as its backend describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotDescription {
    pub format_key: RestoreFormatKey,
    pub description: VmDescription,
    pub template: String,
    pub memory_bytes: u64,
}

/// A checkpoint's memory held whole as one image of its directory: the files a publication
/// encodes as a seed, and the guest regions the image holds back to back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryImageLayout {
    /// The image's file name in the checkpoint's directory.
    pub image: String,
    /// The VMM's state file name in it.
    pub state: String,
    /// The page size.
    pub page_size: u64,
    /// Each region's first guest address and length, in the image's order.
    pub regions: Vec<(u64, u64)>,
    /// The backend's name.
    pub backend: String,
    /// The restore format.
    pub snapshot_format: String,
}

/// A jail's TAP queues lent to a stocked process.
#[derive(Debug)]
pub struct JailClaim<'a> {
    pub jail: u32,
    pub queues: Vec<BorrowedEndpoint<'a>>,
}

/// What the VM uses now. The counters are the VMM's: another VMM of the sandbox counts from zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmUsage {
    pub cpu_usec: u64,
    pub memory_bytes: u64,
    /// The most memory the VMM had; none where the host does not keep it.
    pub memory_peak_bytes: Option<u64>,
    /// None where the host does not count it.
    pub io: Option<VmIo>,
    /// None but on a host that runs its guests with shadow page tables.
    pub shadow_pages: Option<ShadowPages>,
}

/// The shadow page tables that KVM keeps for a guest, which its VMM's group is charged for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowPages {
    /// The tables. Their translations, which take as much again, are not counted apart.
    pub bytes: u64,
    /// The most memory the group may have; none where it has no limit.
    pub limit_bytes: Option<u64>,
}

/// The bytes a VMM read from its devices and wrote to them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmIo {
    pub read_bytes: u64,
    pub write_bytes: u64,
}

/// A reading of what a VM uses, which needs its handle no more: whoever holds a lock for the
/// handle reads after it let go of it. None where the VMM is gone, or its host says nothing.
pub struct UsageRead(Box<dyn FnOnce() -> Option<VmUsage> + Send>);

/// How deep a stock is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StockDepth {
    /// The units that stand ready, those past the target left out.
    pub ready: usize,
    /// The units that the stock keeps ready: its target.
    pub wanted: usize,
}

impl UsageRead {
    /// A reading that `read` takes.
    pub fn new(read: impl FnOnce() -> Option<VmUsage> + Send + 'static) -> Self {
        UsageRead(Box::new(read))
    }

    /// Reads. It may block.
    pub fn read(self) -> Option<VmUsage> {
        (self.0)()
    }
}

impl fmt::Debug for UsageRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UsageRead").finish_non_exhaustive()
    }
}

/// One host feature the driver probed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeLine {
    pub feature: &'static str,
    pub available: bool,
    pub detail: String,
}

/// What a driver's probe found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProbeReport {
    pub lines: Vec<ProbeLine>,
}

fn unsupported<T>(operation: &'static str) -> Result<T> {
    Err(DriverError::unsupported(
        operation,
        "the backend does not offer it",
    ))
}

/// What became of a process that a start gave back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GivenBack {
    /// It was not the driver's to take back: the start claimed it for its VM, and answers for its
    /// end.
    Claimed,
    /// It ended with no VM in it: nothing holds the TAP queue it was given.
    Ended,
    /// It was killed, and its end was not seen in time.
    Ending,
}

/// The driver interface.
pub trait Driver: Send + Sync {
    /// The backend's VM handle.
    type Vm: Vm;

    // ---- facts

    /// What the backend offers.
    fn capabilities(&self) -> &CapabilityMatrix;

    /// The restore format this node writes and reads.
    fn restore_format_key(&self) -> RestoreFormatKey;

    /// The CPU templates this host presents: with no catalog, the template derived from the
    /// host's identity; with one, the qualified entries and the pinned one.
    fn cpu_templates(&self, catalog: Option<&CpuTemplateCatalog>) -> Result<CpuTemplateSet>;

    /// What the host supports, probed at start.
    fn probe(&self) -> ProbeReport {
        ProbeReport::default()
    }

    /// The one guest runtime the node boots, where the backend fixes one.
    fn guest_runtime(&self) -> Option<GuestRuntime> {
        None
    }

    /// The VM's boot shape and current size.
    fn vm_shape(&self, vm: &Self::Vm) -> VmShape;

    /// The VM's description at its current size, where the driver keeps it; none where the
    /// caller reads it from the VM's owner manifest instead.
    fn vm_description(&self, vm: &Self::Vm) -> Option<VmDescription> {
        let _ = vm;
        None
    }

    /// A descriptor that becomes readable when the VMM exits (a pidfd).
    fn exit_fd<'a>(&self, vm: &'a Self::Vm) -> Option<BorrowedFd<'a>> {
        let _ = vm;
        None
    }

    /// The reading of what the VM uses; none where the backend has none.
    fn vm_usage(&self, vm: &Self::Vm) -> Option<UsageRead> {
        let _ = vm;
        None
    }

    /// The reading of what every VMM of the node uses together, from their common group; none
    /// where the backend has none.
    fn usage_of_all(&self) -> Option<UsageRead> {
        None
    }

    /// The VMM processes that stand ready for the next starts; none where the backend keeps none.
    fn process_stock(&self) -> Option<StockDepth> {
        None
    }

    /// How many times the kernel's OOM killer acted in the VM's leaf.
    fn vm_oom_kills(&self, vm: &Self::Vm) -> Option<u64> {
        let _ = vm;
        None
    }

    // ---- lifecycle

    /// Boots a VM.
    fn create(&self, op: OperationId, request: CreateRequest<'_>) -> Result<Self::Vm>;

    /// Restores a VM from a checkpoint; the guest stays paused until `resume_restored`.
    fn restore(&self, op: OperationId, request: RestoreRequest<'_>) -> Result<Self::Vm>;

    /// Advice: the runs a guest restored from an image reads first.
    fn read_ahead(&self, image: &Path, runs: &[ByteRun]) {
        let _ = (image, runs);
    }

    /// Reconnects a restored VM's I/O before its vCPUs run.
    fn reconnect_io(&self, op: OperationId, vm: &Self::Vm) -> Result<()>;

    /// Runs a restored VM's vCPUs.
    fn resume_restored(&self, op: OperationId, vm: &Self::Vm) -> Result<()>;

    /// The guest answered (a cold boot's or a restore's agent answer): the VM is owed its CPU
    /// share now.
    fn guest_answered(&self, vm: &Self::Vm) {
        let _ = vm;
    }

    /// Pauses the guest's vCPUs.
    fn suspend(&self, op: OperationId, vm: &Self::Vm) -> Result<()>;

    /// Runs a suspended guest again. A guest that runs already is a success: the caller may be
    /// a process that asks again after the one that resumed it died.
    fn unsuspend(&self, op: OperationId, vm: &Self::Vm) -> Result<()>;

    /// Starts the VM's end (`SIGKILL`) and answers at once.
    fn end(&self, op: OperationId, vm: &Self::Vm) -> Result<()>;

    /// Waits up to `timeout` for the VMM to exit; none if it still runs.
    fn wait_ended(&self, vm: &Self::Vm, timeout: Duration) -> Option<ExitStatus>;

    /// A watch of the VMM's exit.
    fn when_ended(&self, vm: &Self::Vm) -> ExitWatch;

    /// Ends the VM and releases its handle once the VMM exited. A process that survives
    /// `SIGKILL` for the kill exit bound answers `still_running` and gives the handle back.
    fn kill(
        &self,
        op: OperationId,
        vm: Self::Vm,
    ) -> std::result::Result<Ended, HandleBack<Self::Vm>>;

    // ---- capture

    /// Captures the VM; it runs on and each writable disk is cut.
    fn snapshot(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture>;

    /// A snapshot that also observes the pages the guest wrote since the last one.
    fn snapshot_observed(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture> {
        let _ = (op, vm, request);
        unsupported("snapshot_observed")
    }

    /// Captures the VM whose run ends with the capture, and keeps it paused. The disks' only
    /// names are those of the VM until its caller has given them to the checkpoint and recorded
    /// it: only then the caller ends the VM. Where one of these steps fails it runs the VM again
    /// ([`Driver::resume_held`]).
    fn checkpoint(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture>;

    /// As [`Driver::checkpoint`], for a VM that may run on after its checkpoint is recorded: what
    /// it wrote since its rounds, where it has some.
    fn checkpoint_held(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        request: CaptureRequest<'_>,
    ) -> Result<Capture>;

    /// Runs a held VM again: gives back the rounds and the capture's pages, unpauses, unseals
    /// each writer the capture sealed where no other chain links it, and removes the checkpoint.
    /// A VM that cannot take its pages back answers `not_applied` and does not run.
    fn resume_held(&self, op: OperationId, vm: &Self::Vm, capture: &Capture) -> Result<()>;

    /// Runs an adopted VM again that a control process which is gone left in the middle of a
    /// capture into `dir`: gives back the pages that the capture took, moves each drive off a
    /// writer that is sealed, unpauses, and removes `dir`. A VM that runs already gets its pages
    /// back. One that cannot take them back answers `not_applied` and does not run.
    fn resume_stopped(&self, op: OperationId, vm: &Self::Vm, dir: &Path) -> Result<()>;

    /// Stops the guest for a capture of its disks alone into `dir`: the VMM seals each writable
    /// disk where it is, and no memory is written. As after [`Driver::checkpoint`] the VM stays
    /// paused, and its caller ends it or runs it again ([`Driver::resume_held`]).
    fn checkpoint_disks(&self, op: OperationId, vm: &Self::Vm, dir: &Path) -> Result<()> {
        let _ = (op, vm, dir);
        unsupported("checkpoint_disks")
    }

    /// Cuts the root's delta while the guest runs.
    fn cut_root(&self, op: OperationId, vm: &Self::Vm) -> Result<RootCut> {
        let _ = (op, vm);
        unsupported("cut_root")
    }

    /// Cuts the disks `cuts` of a running VM, in the order given: each writer is sealed by the
    /// VMM between two requests of the guest, under the name its request gives, and the drive
    /// serves a new writer over it. Everything that can refuse is checked for every disk before
    /// the first is cut. An error after a cut stood leaves that sealed file in the VM's chain,
    /// which loses nothing: the guest runs over everything it wrote.
    fn cut_disks(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        let _ = (op, vm, cuts);
        unsupported("cut_disks")
    }

    /// Builds each writer's parent index again where it no longer names the files its names
    /// give; the guest runs on.
    fn index_disks(&self, op: OperationId, vm: &Self::Vm) -> Result<()> {
        let _ = (op, vm);
        unsupported("index_disks")
    }

    // ---- snapshot artifacts

    /// The file of a checkpoint directory that is the backend's checkpoint manifest, which a
    /// publication stores as its canonical bytes; none where the backend writes none.
    fn checkpoint_manifest_file(&self) -> Option<&'static str> {
        None
    }

    /// Describes a checkpoint the backend wrote.
    fn describe_snapshot(&self, dir: &Path) -> Result<Option<SnapshotDescription>> {
        let _ = dir;
        Ok(None)
    }

    /// The layout of a checkpoint's memory where the checkpoint holds it whole as one image;
    /// none for a checkpoint whose memory is a diff or layers, or a backend that says nothing.
    fn memory_image(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        let _ = dir;
        Ok(None)
    }

    /// The layout of a checkpoint's memory where the checkpoint keeps it as layers over a base:
    /// the regions laid back to back as in an image and the VMM's state file, `image` naming the
    /// base as the backend recorded it. None for any other checkpoint, or a backend that says
    /// nothing.
    fn memory_layers_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        let _ = dir;
        Ok(None)
    }

    /// The layout of a checkpoint's memory where the checkpoint holds only the pages written
    /// since the guest was paged in, as a diff file at their image offsets: the regions back to
    /// back as in an image, the VMM's state file, `image` the diff file in the checkpoint's
    /// directory. None for any other checkpoint, or a backend that says nothing.
    fn memory_diff_layout(&self, dir: &Path) -> Result<Option<MemoryImageLayout>> {
        let _ = dir;
        Ok(None)
    }

    /// Records that the memory file of the checkpoint in `dir`, a diff by its record, now holds
    /// every page: the chain the diff completes was laid out whole into that file. Its memory
    /// is an image from then on.
    fn memory_laid_whole(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = (op, dir);
        unsupported("memory_laid_whole")
    }

    /// Checks that this node can restore a checkpoint.
    fn validate_snapshot(&self, dir: &Path) -> Result<()> {
        let _ = dir;
        unsupported("validate_snapshot")
    }

    /// Repairs a checkpoint a crash left half written.
    fn recover_snapshot(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = (op, dir);
        unsupported("recover_snapshot")
    }

    /// Deletes a checkpoint's backend files.
    fn delete_snapshot(&self, op: OperationId, dir: &Path) -> Result<()> {
        let _ = (op, dir);
        unsupported("delete_snapshot")
    }

    /// Records another template reference in a checkpoint.
    fn rebind_snapshot_template(&self, op: OperationId, dir: &Path, template: &str) -> Result<()> {
        let _ = (op, dir, template);
        unsupported("rebind_snapshot_template")
    }

    /// Writes a flat checkpoint (one memory image) from a layered one.
    fn derive_flat_snapshot(&self, op: OperationId, source: &Path, target: &Path) -> Result<()> {
        let _ = (op, source, target);
        unsupported("derive_flat_snapshot")
    }

    // ---- devices

    /// Attaches a filesystem device to a running VM.
    fn attach_fs(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        fs: &FsAttachment,
        socket: BorrowedEndpoint<'_>,
    ) -> Result<()> {
        let _ = (op, vm, fs, socket);
        unsupported("attach_fs")
    }

    /// Detaches a filesystem device by its tag.
    fn detach_fs(&self, op: OperationId, vm: &Self::Vm, tag: &str) -> Result<()> {
        let _ = (op, vm, tag);
        unsupported("detach_fs")
    }

    /// Sets the balloon's target.
    fn balloon(&self, op: OperationId, vm: &Self::Vm, request: BalloonRequest) -> Result<()> {
        let _ = (op, vm, request);
        unsupported("balloon")
    }

    /// Sheds a running booted guest's free pages, within the request's deadline. A shed that
    /// ends short of its goal (its deadline passed, and what it started was ended) answers
    /// `not_applied`: the guest holds what it held, only more pages; one whose end the driver
    /// cannot see answers `indeterminate`.
    fn shed(&self, op: OperationId, vm: &Self::Vm, request: ShedRequest) -> Result<()> {
        let _ = (op, vm, request);
        unsupported("shed")
    }

    // ---- size

    /// Resizes a running VM within its boot shape.
    fn resize(&self, op: OperationId, vm: &Self::Vm, request: ResizeRequest) -> Result<Resized> {
        let _ = (op, vm, request);
        unsupported("resize")
    }

    // ---- rounds

    /// Whether the VM copies its written pages in rounds while it runs.
    fn takes_rounds(&self, vm: &Self::Vm) -> bool {
        let _ = vm;
        false
    }

    /// Copies one round.
    fn take_round(
        &self,
        op: OperationId,
        vm: &Self::Vm,
        request: RoundRequest<'_>,
    ) -> Result<Round> {
        let _ = (op, vm, request);
        unsupported("take_round")
    }

    /// Gives back what the rounds hold.
    fn give_back_rounds(&self, op: OperationId, vm: &Self::Vm) -> Result<()> {
        let _ = (op, vm);
        unsupported("give_back_rounds")
    }

    // ---- inventory

    /// Lists the backend's run directories: each VM whose owner claim matches its process, each
    /// live API socket with no valid claim, and each run directory whose VMM is gone.
    fn discover(&self) -> Result<Discovery>;

    /// Checks a discovered VM's claim, block engine and tracking mode again and binds a handle.
    /// Only [`DriverError::AdoptionRefused`] proves that the VMM is not the one expected. Any other
    /// error proves nothing (a busy VMM, a file that did not read), and the call is made again.
    fn adopt(&self, found: &DiscoveredVm, expect: &AdoptionExpectation) -> Result<Self::Vm>;

    /// Ends a VMM of an earlier start that no file names ([`crate::discovery::UnownedReason::NoManifest`]) with
    /// all that its start made for it. A VMM that a file names, or may name, is kept: an error.
    fn end_nameless(&self, backend_id: BackendId) -> Result<()> {
        let _ = backend_id;
        unsupported("end_nameless")
    }

    /// Takes a copy of each TAP queue back from a running VMM.
    fn tap_queues(&self, vm: &Self::Vm) -> Result<Vec<OwnedFd>> {
        let _ = vm;
        Ok(Vec::new())
    }

    /// Ends the pool stock a previous process left; answers how many units it ended.
    fn reclaim_pool_leftovers(&self) -> Result<usize> {
        unsupported("reclaim_pool_leftovers")
    }

    /// Lends a jail's TAP queues to a stocked process.
    fn claim_jail(&self, op: OperationId, claim: JailClaim<'_>) -> Result<()> {
        let _ = (op, claim);
        unsupported("claim_jail")
    }

    /// Starts the background refill of the process pool.
    fn start_pool_refill(&self) -> Result<()> {
        unsupported("start_pool_refill")
    }

    /// Marks the start of hot work (a create, a resume) the pool's refill yields to. Each begin
    /// is ended by exactly one [`Driver::end_hot_work`].
    fn begin_hot_work(&self) {}

    /// Marks the end of hot work begun with [`Driver::begin_hot_work`].
    fn end_hot_work(&self) {}

    /// Takes a VMM process for a start before its disks are laid out: a stocked process of
    /// `shape` where the pool holds one and the start lends no TAP queue, else one spawned now
    /// with `taps`. Its ID names its chain directory `vms/<backend id>` of the delta root, which
    /// its spawn made and its ruleset grants; the start lays its disks out there and names the
    /// process in [`StartRequest::process`]. A backend with no process to take answers none,
    /// and its start spawns at its `create` or `restore`.
    fn take_process(
        &self,
        op: OperationId,
        shape: JailShape,
        taps: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> Result<Option<BackendId>> {
        let _ = (op, shape, taps, deadline);
        Ok(None)
    }

    /// Gives back a process a start took and started no VM in: it ends, and its directories
    /// go.
    fn give_back_process(&self, op: OperationId, backend_id: BackendId) -> GivenBack {
        let _ = (op, backend_id);
        GivenBack::Claimed
    }

    /// Ends the process stock at the node's stop, after the network recorded its slots: a slot's
    /// TAP has one queue, which the kernel attaches to one open file at a time, so the next
    /// process attaches to every recorded TAP only once no stocked process holds its queue.
    fn end_pool(&self) {}

    /// Names where the jailed partitions' refill takes the network slots their processes are
    /// born holding. A backend that pools no jailed process ignores it.
    fn set_slot_source(&self, source: std::sync::Arc<dyn crate::SlotSource>) {
        let _ = source;
    }

    /// Claims, for a start whose VM has a NIC, a stocked process of the jailed `shape` born
    /// holding a slot's TAP queue, before the start lends its network: `take` is offered the
    /// slot's token and answers whether the start's run took the slot. A taken slot is the
    /// run's, and the process is taken as [`Driver::take_process`] takes one (its ID names its
    /// chain directory; [`Driver::give_back_process`] gives it back); a refused one goes back to
    /// the stock with the process, which ends. None where no process of the shape is stocked or
    /// the slot was refused: the start lends and spawns as before. A claim that finds none
    /// counts the partition's miss and raises its target.
    fn claim_pooled(
        &self,
        op: OperationId,
        shape: JailShape,
        take: &dyn Fn(u64) -> bool,
    ) -> Option<BackendId> {
        let _ = (op, shape, take);
        None
    }
}

#[cfg(test)]
#[path = "driver.test.rs"]
mod tests;
