//! The host side of the driver: the VMM processes it holds and what it asks of the host for them
//! (a process from the stock or spawned inline, the cgroup leaf's files, the owners of the files a
//! VMM is lent). [`VmmHost`] is the boundary: the node's host is [`crate::host::NodeHost`]; a test
//! gives its own, which runs a fake API server where a VMM would listen.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::BackendId;
use agentrun_vmm_driver::discovery::{HostView, PoolLeftover, Presence};
use agentrun_vmm_driver::jail::account::VmmAccount;
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CpuShare, LeafKeeper};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{DriverError, ExitWatch, VmUsage};
use agentrun_vmm_ir::{JailShape, OwnerManifest};

/// A VMM process the driver holds.
pub trait VmmProcess: Send + Sync + fmt::Debug {
    /// The process ID.
    fn pid(&self) -> u32;

    /// The start time in clock ticks, from its `stat`.
    fn start_ticks(&self) -> u64;

    /// Sends `SIGKILL` (through the pidfd, which no reused pid can match).
    fn kill(&self) -> io::Result<()>;

    /// A watch of the process's exit.
    fn exit(&self) -> ExitWatch;

    /// A descriptor that becomes readable when the process exits.
    fn exit_fd(&self) -> Option<BorrowedFd<'_>>;

    /// A copy of the descriptor the process holds at `number` (`pidfd_getfd`).
    fn take_fd(&self, number: i32) -> io::Result<OwnedFd>;

    /// Writes the process's `oom_score_adj`.
    fn set_oom_score_adj(&self, score: i32) -> io::Result<()>;
}

/// What a launch asks.
#[derive(Debug)]
pub struct LaunchRequest<'a> {
    pub shape: JailShape,
    /// The jail's TAP queues, given to the VMM at 3 on.
    pub tap_queues: Vec<BorrowedFd<'a>>,
    /// The chain directory of the VM's writable disks, which its VMM reads and writes; a
    /// pooled process, made for none, serves only a VM without one.
    pub chain_dir: Option<std::path::PathBuf>,
    pub deadline: Instant,
}

/// A process ready to configure: its API socket listens in its run directory's `vmm/`.
pub struct Launched {
    pub backend_id: BackendId,
    pub run_dir: RunDir,
    pub leaf: CgroupLeaf,
    pub process: Arc<dyn VmmProcess>,
    /// A write descriptor of the leaf's `memory.max`, opened when the process was made.
    pub memory_max: Option<File>,
    /// The VMM's account; none where the node changes no owner.
    pub account: Option<VmmAccount>,
    /// Whether the process came from the stock.
    pub pooled: bool,
    /// The OOM score the process runs with now.
    pub oom_score_adj: i32,
    /// The directories of its own its spawn made, `vms/<backend id>` of every delta root (the
    /// first data directory's first), which its ruleset grants as its delta directories; none
    /// where the spawn named its VM's chain directory. A start keeps the one its VM is laid out
    /// in, and the others go.
    pub own_dirs: Vec<std::path::PathBuf>,
    /// How long its spawn waited for its API socket to listen.
    pub awaited: Duration,
    /// The token of the network slot a jailed pooled process was born holding (its TAP queue at
    /// the spawn's first inherited number), until a start's run takes the slot.
    pub slot: Option<u64>,
}

impl fmt::Debug for Launched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Launched")
            .field("backend_id", &self.backend_id)
            .field("run_dir", &self.run_dir.path())
            .field("process", &self.process)
            .field("pooled", &self.pooled)
            .finish_non_exhaustive()
    }
}

/// A running VMM a restarted node opened again.
pub struct Adopted {
    pub process: Arc<dyn VmmProcess>,
    pub leaf: CgroupLeaf,
    pub memory_max: Option<File>,
    pub account: Option<VmmAccount>,
}

impl fmt::Debug for Adopted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Adopted")
            .field("process", &self.process)
            .field("leaf", &self.leaf)
            .finish_non_exhaustive()
    }
}

/// What the driver asks of its host.
pub trait VmmHost: Send + Sync + fmt::Debug {
    /// A process of the shape: from the stock where one is ready, else spawned inline. A failure
    /// leaves nothing behind and answers `not_applied`.
    fn launch(&self, request: LaunchRequest<'_>) -> Result<Launched, DriverError>;

    /// Opens a running VMM that an owner manifest names.
    fn adopt(&self, manifest: &OwnerManifest, run_dir: &RunDir) -> Result<Adopted, DriverError>;

    /// What discovery reads of the host's processes.
    fn view(&self) -> &dyn HostView;

    /// Whether a process is in the leaf of `backend_id`.
    fn in_leaf(&self, backend_id: BackendId) -> Presence {
        let _ = backend_id;
        Presence::Unknown
    }

    /// Ends a VMM of an earlier start that no file names, with its leaf and its directories.
    fn end_nameless(&self, backend_id: BackendId) -> Result<(), DriverError> {
        let _ = backend_id;
        Err(DriverError::unsupported(
            "end_nameless",
            "this host keeps no leaves",
        ))
    }

    /// Writes the leaf's `memory.max`, through `file` where the host opened one.
    fn set_memory_max(&self, leaf: &CgroupLeaf, file: Option<&File>, bytes: u64) -> io::Result<()>;

    /// Puts what the page cache holds of `file` alone on the disk, and waits for it.
    fn write_back(&self, file: &File) -> io::Result<()> {
        agentrun_vmm_driver::write_back(file)
    }

    /// The leaf's `memory.current`.
    fn memory_current(&self, leaf: &CgroupLeaf) -> io::Result<u64>;

    /// Writes the vCPU child's `cpu.max`.
    fn set_vcpu_cap(&self, leaf: &CgroupLeaf, vcpus: u32) -> io::Result<()>;

    /// Writes the leaf's CPU share now, for a VM of a new size.
    fn write_share(&self, leaf: &CgroupLeaf, share: CpuShare) -> io::Result<()>;

    /// The keeper of the leaves, which writes the share a claim is owed off the start's path.
    fn leaves(&self) -> &LeafKeeper<CgroupLeaf>;

    /// What the leaf uses now.
    fn usage(&self, leaf: &CgroupLeaf) -> Option<VmUsage>;

    /// What every leaf uses together now, read from their common group.
    fn usage_of_all(&self) -> Option<VmUsage> {
        None
    }

    /// How many times the OOM killer acted in the leaf.
    fn oom_kills(&self, leaf: &CgroupLeaf) -> Option<u64>;

    /// Gives a file the VMM is lent to its account (`Some`), or back to user 0 (`None`). A host
    /// that changes no owner does nothing.
    fn give(&self, path: &Path, account: Option<&VmmAccount>) -> io::Result<()>;

    /// Makes a file a VMM reads but does not own (a restore's linked checkpoint, a sealed delta)
    /// readable by the VMMs' group; a file with no write bit gets none.
    fn share(&self, path: &Path) -> io::Result<()>;

    /// Retires the leaf of a VM that ended; where its exit was `unseen` the leaf has time to empty.
    fn retire(&self, leaf: CgroupLeaf, unseen: bool);

    /// Ends the stock a previous process left; answers how many it ended.
    fn reclaim(&self, leftovers: &[PoolLeftover]) -> Result<usize, DriverError>;

    /// Starts the stock's background refill.
    fn start_refill(&self) -> Result<(), DriverError>;

    /// Marks the start of hot work the stock's refill yields to.
    fn begin_hot_work(&self) {}

    /// Marks the end of hot work begun with [`VmmHost::begin_hot_work`].
    fn end_hot_work(&self) {}

    /// How deep the stock is; none where the host keeps none.
    fn stock_depth(&self) -> Option<agentrun_vmm_driver::StockDepth> {
        None
    }

    /// Ends the stock and stops its refill, at the node's stop.
    fn end_stock(&self) {}

    /// Names where the jailed partitions' refill takes its network slots.
    fn set_slot_source(&self, source: std::sync::Arc<dyn agentrun_vmm_driver::SlotSource>) {
        let _ = source;
    }

    /// A stocked process of the jailed `shape`, born holding a slot's TAP queue; none where the
    /// stock holds none (the take counts the partition's miss and raises its target).
    fn claim_jailed(&self, shape: agentrun_vmm_ir::JailShape) -> Option<Launched> {
        let _ = shape;
        None
    }

    /// A process that held the slot `token` ended with no VM and no run took the slot: it goes
    /// back to the network's stock.
    fn slot_returned(&self, token: u64) {
        let _ = token;
    }
}
