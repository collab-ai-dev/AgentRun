//! I/O: each file kind's reads and writes, `poll`, `select` and `epoll`, `splice` and `sendfile`,
//! inotify and `O_ASYNC`, `ioctl`, and the descriptor makers of pipes, eventfds and memfds.
//!
//! **Owner: step S7 (I/O and pseudo files, with `pseudo`).** It plugs in at [`register`] (the
//! I/O calls), [`SpaceIo`] and [`HostIo`] (its parts of the space and the host: I/O on
//! application pages; pipes, eventfds, memfds, epoll, inotify, transfers), the serve's hooks
//! [`file_kinds`] and [`after_call`], the guarded enter's [`async_signals_regular_io`], and its
//! parts of the state objects (`kernel.io`: the `O_ASYNC` flags; `thread.io`: the `epoll` and
//! copy buffers a thread keeps).
//!
//! | Module | Holds |
//! |---|---|
//! | [`file`] | The open file as I/O sees it, the sentry's own file objects, the descriptor seam |
//! | [`user`] | Reads of application memory: buffers, vectors, strings, the checks of a range |
//! | [`rw`] | `read`, `write` and their vectored and positioned forms, `lseek` |
//! | [`make`] | `pipe`, `pipe2`, `eventfd`, `eventfd2`, `memfd_create` |
//! | [`poll`] | `poll`, `ppoll`, `select`, `pselect6` and the readiness of a file |
//! | [`epoll`] | `epoll_create*`, `epoll_ctl`, the `epoll` waits |
//! | [`ready`] | The wait of a blocking call until a descriptor is ready, beside an unread socket error |
//! | [`splice`] | `sendfile`, `splice`, `tee`, `copy_file_range`, `vmsplice` |
//! | [`inotify`] | `inotify_init*`, `inotify_add_watch`, `inotify_rm_watch` |
//! | [`ioctl`] | `ioctl`: the generic requests and each kind's |
//! | [`fcntl`] | `fcntl`, `flock`, `fsync`, `fdatasync`, `ftruncate`, `fallocate`, `readahead`, `fadvise64`, `sync_file_range` |
//! | [`asyncio`] | `O_ASYNC`: the kinds of a call and the look after it |
//! | [`sig`] | The signals an I/O call raises (`SIGPIPE`, `SIGXFSZ`), through the signals' queues |

pub mod aio;
pub mod asyncio;
pub mod carry;
pub mod epoll;
pub mod fcntl;
pub mod file;
pub mod fileioctl;
pub mod inotify;
pub mod ioctl;
pub mod locks;
pub mod make;
pub mod mirror;
pub mod poll;
pub mod ready;
pub mod rw;
pub mod sig;
pub mod splice;
pub mod user;

use std::sync::Arc;

pub use asyncio::{ALL_KINDS, after_call, async_signals_regular_io, file_kinds};
pub use file::{Device, FileRef, IoObject, PollSource, SentryFile, SentryKind, Sink};

use crate::platform::{Host, SysResult};
use crate::sys::CallTable;

/// Registers the I/O calls.
pub(crate) fn register(table: &mut CallTable) {
    rw::register(table);
    make::register(table);
    poll::register(table);
    epoll::register(table);
    splice::register(table);
    inotify::register(table);
    ioctl::register(table);
    fcntl::register(table);
    aio::register(table);
}

/// The sentry-wide part, `kernel.io`.
#[derive(Debug, Default)]
pub struct KernelPart {
    /// `O_ASYNC`: the union of the armed files' kinds and whether any file is armed.
    pub asyncio: asyncio::AsyncState,
    /// The `O_ASYNC` owners and signals of the open files that have one.
    pub owners: fcntl::Owners,
    /// The record-lock table.
    pub locks: Arc<locks::LockTable>,
    /// The sum of the AIO contexts' capacities.
    pub aio: aio::AioTotal,
    /// The inotify watches of `/proc` and `/sys` nodes, through their mirrors.
    pub mirrors: mirror::Mirrors,
}

impl KernelPart {
    /// The part; `guest_record_locks` keeps each record lock of a real descriptor in the guest
    /// kernel as well, so a process outside the sentry excludes the tenants.
    pub fn new(_host: &Arc<dyn Host>, guest_record_locks: bool) -> SysResult<KernelPart> {
        Ok(KernelPart {
            locks: Arc::new(locks::LockTable::new(guest_record_locks)),
            ..KernelPart::default()
        })
    }
}

/// The process's part, `process.io`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.io`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.io`.
#[derive(Debug, Default)]
pub struct ThreadPart {}

/// The context's part, `ctx.io`: the buffers a thread keeps between its calls, which only the
/// thread reaches. A masked wait's saved mask and an interrupted `poll`'s restart block are the
/// signals subsystem's (`ctx.signals`).
#[derive(Debug, Default)]
pub struct ContextPart {
    /// The `epoll` wait's buffer of the guest's events, kept up to 1,024 events.
    pub epoll_events: Vec<(u32, u64)>,
}

/// The I/O part of the space: `IO` requests on application pages.
pub trait SpaceIo {
    /// One `IO` request: `op` is `IO_READ`, `IO_WRITE`, `IO_PREAD` or `IO_PWRITE` (the positioned
    /// two at `offset`); each range is `(addr, len)`, at most 64 ranges and 1 MiB. Answers the
    /// bytes moved, or the guest's errno.
    fn io(&self, op: u32, fd: i32, ranges: &[(u64, u64)], offset: u64) -> SysResult<u64>;

    /// `sendmsg` of socket `fd` from the application's ranges (`IO` op 6), with the address and
    /// control messages from the sentry's buffers; `None` where the space does not offer it.
    fn net_send(
        &self,
        _fd: i32,
        _ranges: &[(u64, u64)],
        _name: &[u8],
        _control: &[u8],
        _flags: i32,
    ) -> Option<SysResult<u64>> {
        None
    }

    /// `recvmsg` of socket `fd` into the application's ranges (`IO` op 5), the address and
    /// control messages into the sentry's buffers; `None` where the space does not offer it.
    fn net_recv(
        &self,
        _fd: i32,
        _ranges: &[(u64, u64)],
        _name: &mut [u8],
        _control: &mut [u8],
        _flags: i32,
    ) -> Option<SysResult<Received>> {
        None
    }
}

/// What a received message answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub bytes: u64,
    /// The address's size as received, which may exceed the room given.
    pub name_len: u32,
    /// The bytes of control messages written.
    pub control_len: u32,
    pub msg_flags: i32,
}

/// The I/O part of the host: the real objects of the I/O calls and the guest's I/O on them.
/// Every descriptor it makes is close-on-exec and non-blocking.
pub trait HostIo {
    /// A pipe: (read end, write end); `packet` makes it `O_DIRECT`.
    fn io_pipe(&self, packet: bool) -> SysResult<(i32, i32)>;

    /// An eventfd with its count and its semaphore mode.
    fn io_eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32>;

    /// A memfd named `name` (at most 249 bytes), with sealing allowed when asked.
    fn io_memfd(&self, name: &[u8], sealing: bool) -> SysResult<i32>;

    /// A read into the sentry's buffer, at `offset` when given.
    fn io_read(&self, fd: i32, buf: &mut [u8], offset: Option<u64>) -> SysResult<usize>;

    /// A write from the sentry's buffer, at `offset` when given.
    fn io_write(&self, fd: i32, buf: &[u8], offset: Option<u64>) -> SysResult<usize>;

    /// `lseek`.
    fn io_lseek(&self, fd: i32, offset: i64, whence: u32) -> SysResult<u64>;

    /// The size of the file (`st_size`).
    fn io_size(&self, fd: i32) -> SysResult<u64>;

    /// `FIONREAD`.
    fn io_fionread(&self, fd: i32) -> SysResult<i32>;

    /// A duplicate of a real descriptor, close-on-exec.
    fn io_dup(&self, fd: i32) -> SysResult<i32>;

    /// `fsync` or `fdatasync`.
    fn io_fsync(&self, fd: i32, data_only: bool) -> SysResult<()>;

    /// A real `epoll`, close-on-exec.
    fn epoll_create(&self) -> SysResult<i32>;

    /// `epoll_ctl` with the 12-byte event.
    fn epoll_ctl(&self, epfd: i32, op: u32, fd: i32, events: u32, data: u64) -> SysResult<()>;

    /// Takes at most `max` events with no wait, into `out` (cleared first).
    fn epoll_take(&self, epfd: i32, out: &mut Vec<(u32, u64)>, max: usize) -> SysResult<usize>;

    /// The guest's `splice` (always with `SPLICE_F_NONBLOCK`); the offsets, when given, move.
    fn io_splice(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
        flags: u32,
    ) -> SysResult<usize>;

    /// The guest's `tee` (always with `SPLICE_F_NONBLOCK`).
    fn io_tee(&self, fd_in: i32, fd_out: i32, len: usize, flags: u32) -> SysResult<usize>;

    /// The guest's `sendfile`; the offset, when given, moves.
    fn io_sendfile(
        &self,
        out_fd: i32,
        in_fd: i32,
        offset: Option<&mut u64>,
        count: usize,
    ) -> SysResult<usize>;

    /// The guest's `copy_file_range`; the offsets, when given, move.
    fn io_copy_file_range(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
    ) -> SysResult<usize>;

    /// An inotify instance.
    fn inotify_init(&self) -> SysResult<i32>;

    /// Watches the file a real descriptor names (`/proc/self/fd/<fd>`, never a path).
    fn inotify_add_watch(&self, ifd: i32, target: i32, mask: u32) -> SysResult<i32>;

    fn inotify_rm_watch(&self, ifd: i32, wd: i32) -> SysResult<()>;

    /// Makes, as the sentry, the mirror of the sentry tree node at `path` (absolute, plain names)
    /// in the scratch tmpfs: the directories along its path, and the node, a file of one newline
    /// byte of mode 0666, or with `entries` a directory holding such a file for each. Answers an
    /// `O_PATH` descriptor of the node. `ENOENT` where the sentry has no scratch tmpfs.
    fn mirror_make(&self, _path: &[u8], _entries: Option<&[Vec<u8>]>) -> SysResult<i32> {
        Err(crate::platform::Errno::ENOENT)
    }

    /// Opens the mirror of `path` with `flags`, in the worn identity.
    fn mirror_open(&self, _path: &[u8], _flags: u32) -> SysResult<i32> {
        Err(crate::platform::Errno::ENOENT)
    }

    /// Removes the mirror of `path` with its tree, then each directory above it that holds
    /// nothing else.
    fn mirror_remove(&self, _path: &[u8]) {}

    /// The watch descriptors the guest's inotify instance `ifd` holds now; none where they cannot
    /// be read.
    fn inotify_watches(&self, _ifd: i32) -> Option<Vec<i32>> {
        None
    }

    /// The guest's `getrandom`, at most 1 MiB.
    fn io_random(&self, buf: &mut [u8]) -> SysResult<usize>;

    /// The guest's `fcntl` of a command that reaches the real descriptor: `F_SETFL` (`O_APPEND`,
    /// `O_DIRECT`, `O_NOATIME`), `F_GETFL` of a description shared outside the sentry, the pipe
    /// sizes, the seals.
    fn io_fcntl(&self, fd: i32, cmd: u32, arg: u64) -> SysResult<i64>;

    /// The guest's `flock`.
    fn io_flock(&self, fd: i32, op: u32) -> SysResult<()>;

    /// The guest's `F_SETLK` of the bytes `[start, end]` of a real descriptor, never blocking:
    /// `write` `None` frees them, `Some(true)` takes a write lock. `EAGAIN` or `EACCES` where a
    /// holder outside the sentry conflicts; another refusal (a filesystem that holds no record
    /// lock) leaves the sentry's own table the only exclusion. `end` is the last byte, `i64::MAX`
    /// for the rest of the file. A host of no real locks answers success.
    fn io_setlk(&self, _fd: i32, _write: Option<bool>, _start: u64, _end: u64) -> SysResult<()> {
        Ok(())
    }

    /// The guest's `F_GETLK` of the bytes `[start, end]` of a real descriptor: a conflicting
    /// range of a holder outside the sentry as its type, first byte and last byte; none where
    /// nothing outside holds them. The sentry's own locks never answer, because the guest kernel
    /// holds them under the sentry's own process and `F_GETLK` reports no lock of its caller.
    fn io_getlk(
        &self,
        _fd: i32,
        _write: bool,
        _start: u64,
        _end: u64,
    ) -> SysResult<Option<(bool, u64, u64)>> {
        Ok(None)
    }

    fn io_ftruncate(&self, fd: i32, len: i64) -> SysResult<()>;

    fn io_fallocate(&self, fd: i32, mode: u32, offset: i64, len: i64) -> SysResult<()>;

    fn io_fadvise(&self, fd: i32, offset: i64, len: i64, advice: u32) -> SysResult<()>;

    fn io_sync_file_range(&self, fd: i32, offset: i64, nbytes: i64, flags: u32) -> SysResult<()>;

    /// A file of the guest's `/proc` the sentry may read (`cpuinfo`, `meminfo`, `loadavg`, ...),
    /// read whole from its own private procfs, at most 1 MiB.
    fn guest_proc(&self, name: &[u8]) -> SysResult<Vec<u8>>;

    /// A node of the guest's sysfs tree `tree` at `path` below the tree's root (empty: the root):
    /// a directory's files and directories (no links), or a file's bytes, at most 64 KiB. Opened
    /// beneath the tree's descriptor with no link followed; a name outside `[A-Za-z0-9_.:-]`
    /// `ENOENT`, and so is every node of a tree the sentry did not open.
    fn guest_sys(&self, _tree: SysTree, _path: &[u8]) -> SysResult<GuestSys> {
        Err(crate::platform::Errno::ENOENT)
    }

    /// The guest's `status` of the sentry thread `host_tid`, with its voluntary and involuntary
    /// switches when it took its tenant thread; else the sentry process's `status` with no base;
    /// none when neither reads.
    fn sentry_thread_status(&self, _host_tid: i32) -> Option<(Vec<u8>, Option<[u64; 2]>)> {
        None
    }

    /// A network file of the guest's `/proc` (`tcp`, `unix`, ...) of the first network namespace,
    /// read through the calling sentry thread's own process directory, at most 1 MiB.
    fn guest_net(&self, _name: &[u8]) -> SysResult<Vec<u8>> {
        Err(crate::platform::Errno::ENOENT)
    }

    /// The guest's `ioctl` of a file request whose argument the sentry holds in `arg`, read and
    /// written in place (the attribute flags, `fsxattr`, the extent map); answers the call's value.
    fn io_ioctl(&self, _fd: i32, _request: u32, _arg: &mut [u8]) -> SysResult<i64> {
        Err(crate::platform::Errno::ENOTTY)
    }
}

/// A guest sysfs tree the sentry's `/sys` shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SysTree {
    /// `/sys/devices/system/cpu`.
    Cpu,
    /// `/sys/devices/system/node`.
    Node,
    /// The sentry's own cgroup2 directory.
    Cgroup,
}

/// What a node of a guest sysfs tree is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestSys {
    /// A directory: each entry's name and whether it is a directory.
    Dir(Vec<(Vec<u8>, bool)>),
    /// A file's bytes.
    File(Vec<u8>),
}
