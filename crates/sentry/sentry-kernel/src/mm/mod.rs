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

    /// Reads at `offset` of an opened program.
    fn exec_read(&self, fd: i32, offset: u64, buf: &mut [u8]) -> SysResult<usize>;

    /// One data sync of a file a shared mapping maps.
    fn sync_data(&self, fd: i32) -> SysResult<()>;

    /// The guest's global memory barrier.
    fn membarrier_global(&self) -> SysResult<()>;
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
pub struct ThreadPart {}

/// The context's part, `ctx.mm`.
#[derive(Debug, Default)]
pub struct ContextPart {}
