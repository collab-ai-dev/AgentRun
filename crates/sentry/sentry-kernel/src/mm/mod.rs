//! Memory: each mapping's record and its placement, the memory calls, locks as marks, the memory
//! watch's view of a process.
//!
//! **Owner: step S4 (processes and memory, with `proc` and `exec`).** It plugs in at
//! [`register`] (`mmap`, `munmap`, `mprotect`, `brk`, `mremap`, `madvise`, `mincore`, `msync`,
//! the `mlock` family, `membarrier`, the refused key and `rseq` calls), [`SpaceMm`] and
//! [`HostMm`] (its parts of the space and the host: mappings, fork and handles of a space; the
//! exec's reads of a program, random bytes and syncs of the host), the spawn's hook
//! [`ProcessPart::for_spawn`] (step 6: the address map with the sentry's reserved ranges), and
//! its parts of the state objects (`kernel.mm`: `vm.max_map_count` and the counter of shared
//! objects; `process.mm`: the sharing slot of the address map).
//!
//! - [`record`]: the mapping record and its invariants;
//! - [`place`]: the per-image places;
//! - [`calls`]: the memory calls.

pub mod calls;
pub mod place;
pub mod policy;
pub mod record;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub use record::{AddressMap, Backing, Layout, MapFile, Mapping, Named};

use crate::exec::ExecFile;
use crate::kernel::Kernel;
use crate::lock::{Lock, Slot};
use crate::platform::{Errno, Host, Space, SysResult};
use crate::sys::CallTable;

/// Registers the memory calls.
pub(crate) fn register(table: &mut CallTable) {
    calls::register(table);
    policy::register(table);
}

/// One `MMAP` request: always fixed at `addr`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpaceMap {
    pub addr: u64,
    pub len: u64,
    pub offset: u64,
    pub prot: u32,
    pub shared: bool,
    pub noreserve: bool,
    pub populate: bool,
    /// The real descriptor of a file mapping; `None` maps anonymous memory.
    pub fd: Option<i32>,
}

/// The memory part of the space: map, unmap, protect, advise, remap, set executable, the vDSO,
/// fork and handles. Each answers the guest kernel's own errno.
pub trait SpaceMm {
    /// Maps fixed at `req.addr`, replacing what was there.
    fn map(&self, req: &SpaceMap) -> SysResult<()>;

    fn unmap(&self, addr: u64, len: u64) -> SysResult<()>;

    fn protect(&self, addr: u64, len: u64, prot: u32) -> SysResult<()>;

    /// An advice of the switcher's list; any other answers `EINVAL`.
    fn advise(&self, addr: u64, len: u64, advice: i32) -> SysResult<()>;

    /// Remaps in place (`new_addr` `None`) or moves to the fixed `new_addr`, replacing what was
    /// there.
    fn remap(&self, old: u64, old_len: u64, new_addr: Option<u64>, new_len: u64) -> SysResult<()>;

    /// Makes the file of `fd` the space's executable: `ETXTBSY` while it is open for writing.
    fn set_exe(&self, fd: i32) -> SysResult<()>;

    /// A copy-on-write clone of the space, after the deferred writes are flushed.
    fn fork(&self) -> SysResult<Arc<dyn Space>>;

    /// A new handle of the same address space, for a new thread.
    fn handle(&self) -> SysResult<Arc<dyn Space>>;

    /// The vDSO's text address, 0 for a space with none.
    fn vdso(&self) -> u64 {
        0
    }
}

/// The memory part of the host: what an exec and the memory calls ask of the guest kernel
/// beside a space.
pub trait HostMm {
    /// Fills `buf` from the guest kernel's random generator.
    fn exec_random(&self, buf: &mut [u8]) -> SysResult<()>;

    /// `AT_MINSIGSTKSZ` of the sentry's own auxiliary vector; 0 when the guest kernel names none.
    fn exec_minsigstksz(&self) -> u64 {
        0
    }

    /// Opens a program or an interpreter for an exec, with the worn identity: read-only and
    /// non-blocking, its execute right checked, a link followed. Answers the descriptor and what
    /// the exec checks of the file.
    fn exec_open(&self, path: &[u8]) -> SysResult<ExecFile>;

    /// Whether the host opens a program below a directory of the view
    /// ([`HostMm::exec_open_at`]): the exec's lookup then goes through the caller's view, its
    /// links and its root, and the view mount the lookup resolved decides `noexec` and `nosuid`.
    /// A host that answers false opens a program by its absolute path ([`HostMm::exec_open`]).
    fn exec_opens_at(&self) -> bool {
        false
    }

    /// Opens the program `name` below the directory `dir` with the lookup's resolve flags (a
    /// link on the way answers `ELOOP`, which sends the lookup to the sentry's walk), in the worn
    /// identity: read-only and non-blocking, a regular file's execute right checked. Answers the
    /// descriptor and every attribute the exec checks; `noexec` is the guest mount's, and
    /// `nosuid` is left to the view.
    fn exec_open_at(&self, _dir: i32, _name: &[u8], _resolve: u64) -> SysResult<ExecFile> {
        Err(Errno::ENOSYS)
    }

    /// The program a descriptor names (any access mode, `O_PATH` too), in the worn identity: a
    /// regular file's execute right checked, and whether the worn identity may read it. Answers
    /// every attribute the exec checks, with `fd` itself; the descriptor stays the caller's.
    fn exec_check(&self, _fd: i32) -> SysResult<ExecFile> {
        Err(Errno::ENOSYS)
    }

    /// Opens the object of descriptor `fd` again, read-only and non-blocking, through the
    /// sentry's own link of it (`/proc/self/fd/<fd>`), in the identity the thread wears now (the
    /// caller wears the sentry's own first) and with no right checked beyond the guest's own.
    /// Answers the new descriptor and every attribute; the caller compares the device and inode.
    fn exec_reopen(&self, _fd: i32) -> SysResult<ExecFile> {
        Err(Errno::ENOSYS)
    }

    /// Reads at `offset` of an opened program.
    fn exec_read(&self, fd: i32, offset: u64, buf: &mut [u8]) -> SysResult<usize>;

    /// One data sync of a file a shared mapping maps.
    fn sync_data(&self, fd: i32) -> SysResult<()>;

    /// The guest's global memory barrier.
    fn membarrier_global(&self) -> SysResult<()>;

    /// The guest's own `sched_yield` of the calling sentry thread.
    fn sched_yield(&self) {
        std::thread::yield_now();
    }

    /// Sets the guest nice of sentry thread `tid` (0 or above). A value other than the one every
    /// sentry thread inherited stops thread reuse.
    fn set_nice(&self, _tid: i32, _nice: i32) -> SysResult<()> {
        Ok(())
    }

    /// The calling sentry thread's round-robin interval: seconds and nanoseconds.
    fn rr_interval(&self) -> SysResult<(i64, i64)> {
        Err(Errno::ENOSYS)
    }

    /// The size in bytes of the guest's CPU mask (`cpumask_size`), at most 1,024.
    fn cpu_mask_size(&self) -> usize {
        8
    }

    /// The CPU mask of sentry thread `tid` into `buf`; answers the bytes written, or the guest's
    /// `EINVAL` for a buffer short of its CPUs.
    fn sched_getaffinity(&self, _tid: i32, _buf: &mut [u8]) -> SysResult<usize> {
        Err(Errno::ENOSYS)
    }

    /// Sets the CPU mask of sentry thread `tid`; the guest cuts or zero-fills `mask` to its own
    /// size. A mask other than the one every sentry thread inherited stops thread reuse.
    fn sched_setaffinity(&self, _tid: i32, _mask: &[u8]) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// The guest's 112-byte `sysinfo` record.
    fn sysinfo(&self, _out: &mut [u8; 112]) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// The guest's `getrandom` with `flags` into `buf`; answers the bytes it gave.
    fn getrandom(&self, buf: &mut [u8], _flags: u32) -> SysResult<usize> {
        self.exec_random(buf).map(|()| buf.len())
    }
}

/// The sentry-wide part, `kernel.mm`.
#[derive(Debug)]
pub struct KernelPart {
    /// `vm.max_map_count`.
    pub max_map_count: AtomicUsize,
    next_object: AtomicU64,
}

impl Default for KernelPart {
    fn default() -> KernelPart {
        KernelPart {
            max_map_count: AtomicUsize::new(record::MAX_MAP_COUNT),
            next_object: AtomicU64::new(1),
        }
    }
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }

    /// A new shared anonymous object's ID.
    pub fn new_object(&self) -> u64 {
        self.next_object.fetch_add(1, Ordering::Relaxed)
    }

    /// `vm.max_map_count` now.
    pub fn map_limit(&self) -> usize {
        self.max_map_count.load(Ordering::Relaxed)
    }
}

/// The process's part, `process.mm`.
pub struct ProcessPart {
    /// The sharing slot of the address map: shared by `vfork` and `CLONE_VM`, swapped by an
    /// exec.
    pub map: Slot<Lock<AddressMap>>,
}

impl fmt::Debug for ProcessPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessPart").finish_non_exhaustive()
    }
}

impl Default for ProcessPart {
    fn default() -> ProcessPart {
        ProcessPart::with(AddressMap::default())
    }
}

impl ProcessPart {
    /// A part whose slot holds `map`.
    pub fn with(map: AddressMap) -> ProcessPart {
        ProcessPart {
            map: Slot::new(Arc::new(Lock::new(map))),
        }
    }

    /// A part that shares `map` (`CLONE_VM`).
    pub fn sharing(map: Arc<Lock<AddressMap>>) -> ProcessPart {
        ProcessPart {
            map: Slot::new(map),
        }
    }

    /// Step 6 of a spawn: an address map with the sentry's reserved ranges.
    pub fn for_spawn(kernel: &Kernel) -> SysResult<ProcessPart> {
        Ok(ProcessPart::with(AddressMap::new(
            kernel.host().reserved_ranges(),
        )))
    }
}

/// The part under the process's state lock, `state.mm`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.mm`.
#[derive(Debug, Default)]
pub struct ThreadPart {
    /// The thread's NUMA policy word (mode and mode flags), 0 for the default; inherited.
    pub policy: std::sync::atomic::AtomicU32,
}

/// The context's part, `ctx.mm`.
#[derive(Debug, Default)]
pub struct ContextPart {}
