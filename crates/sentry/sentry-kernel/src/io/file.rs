//! The open file as the I/O calls see it: the files subsystem's [`OpenFile`] with its
//! [`FileKind`], and the sentry's own file objects behind [`SentryFile`].
//!
//! A file the sentry serves itself (a device, a pseudo file, a terminal side, an `epoll`) keeps an
//! [`IoObject`] as its open file's object: the I/O calls find it there and call its operations.
//! Another subsystem's kind (a signalfd, a pidfd, a message queue) serves reads, writes, waits and
//! `ioctl` requests the same way, by wrapping its object in an [`IoObject`].

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::types::{FileId, Stat};
use crate::fs::{FileKind, FileObject, OpenFile, OpenFileInit};
use crate::platform::{Errno, HostFd, POLLIN, POLLOUT, SysResult};

pub use crate::fs::types::{
    O_ACCMODE, O_APPEND, O_ASYNC, O_CLOEXEC, O_DIRECT, O_DIRECTORY, O_DSYNC, O_LARGEFILE,
    O_NOATIME, O_NOCTTY, O_NOFOLLOW, O_NONBLOCK, O_PATH, O_RDONLY, O_RDWR, O_WRONLY,
};

/// `POLLRDNORM` and `POLLWRNORM`.
pub const POLLRDNORM: i16 = 0x40;
pub const POLLWRNORM: i16 = 0x100;
pub const POLLRDBAND: i16 = 0x80;
pub const POLLWRBAND: i16 = 0x200;
/// The kernel's default mask of a file with nothing to poll.
pub const DEFAULT_POLLMASK: i16 = POLLIN | POLLOUT | POLLRDNORM | POLLWRNORM;

/// A counted reference to an open file.
pub type FileRef = Arc<OpenFile>;

/// An entry of a directory of the sentry's own: its name and its `d_type`.
pub type Entry = (Vec<u8>, u8);

/// The devices the sentry serves itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Null,
    Zero,
    Full,
    Random,
    Urandom,
}

/// The finer kind of a sentry file, beside its open file's [`FileKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentryKind {
    Device(Device),
    /// A rendered file of `/proc`; `sysctl` for a file of `/proc/sys`.
    Proc {
        sysctl: bool,
    },
    /// A file of `/sys`.
    Sys,
    PseudoDir,
    /// `/proc/<pid>/mem`.
    ProcMem,
    /// A terminal's master (`/dev/ptmx`) side.
    Master,
    /// A terminal's slave (`/dev/pts/N`) side.
    Slave,
    Epoll,
    /// Another subsystem's object.
    Other,
}

/// What a wait polls for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollSource {
    /// Nothing to poll: always these events (the default mask; `/dev/random` input only).
    Always(i16),
    /// A real descriptor that stands for the file (a real file, the real `epoll`, an eventfd).
    Fd(i32),
    /// A terminal side: its read mirror for input and its room mirror for output.
    Terminal { read: i32, room: i32 },
}

/// Where a read of a sentry file puts its bytes: a buffer of the sentry's, or a pipe a `splice`
/// writes. A sink may take fewer bytes than it is given; only the bytes it takes leave the file.
pub trait Sink {
    /// The bytes the sink can take at most.
    fn room(&self) -> usize;
    /// Takes a prefix of `bytes`; answers its length.
    fn take(&mut self, bytes: &[u8]) -> SysResult<usize>;
    /// Takes `n` zeros, in pieces of a static zeroed page; stops short where a piece is.
    fn take_zeros(&mut self, n: usize) -> SysResult<usize> {
        static ZEROS: [u8; 4096] = [0; 4096];
        let mut done = 0;
        while done < n {
            let piece = (n - done).min(ZEROS.len());
            let took = self.take(&ZEROS[..piece])?;
            done += took;
            if took < piece {
                break;
            }
        }
        Ok(done)
    }
}

/// A sink into a buffer of the sentry's, bounded by `limit`.
#[derive(Debug)]
pub struct BufSink<'a> {
    pub buf: &'a mut Vec<u8>,
    pub limit: usize,
}

impl Sink for BufSink<'_> {
    fn room(&self) -> usize {
        self.limit.saturating_sub(self.buf.len())
    }

    fn take(&mut self, bytes: &[u8]) -> SysResult<usize> {
        let n = bytes.len().min(self.room());
        self.buf.extend_from_slice(&bytes[..n]);
        Ok(n)
    }

    fn take_zeros(&mut self, n: usize) -> SysResult<usize> {
        let n = n.min(self.room());
        let len = self.buf.len();
        self.buf.resize(len + n, 0);
        Ok(n)
    }
}

/// A sink into a slice on the caller's stack: `len` bytes of it are filled.
#[derive(Debug)]
pub struct SliceSink<'a> {
    pub buf: &'a mut [u8],
    pub len: usize,
}

impl Sink for SliceSink<'_> {
    fn room(&self) -> usize {
        self.buf.len() - self.len
    }

    fn take(&mut self, bytes: &[u8]) -> SysResult<usize> {
        let n = bytes.len().min(self.room());
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
        Ok(n)
    }

    fn take_zeros(&mut self, n: usize) -> SysResult<usize> {
        let n = n.min(self.room());
        self.buf[self.len..self.len + n].fill(0);
        self.len += n;
        Ok(n)
    }
}

/// A file object of the sentry's own. Each operation defaults to the kernel's answer of a file
/// without it. An object that has a position keeps it itself: each open makes its own object.
pub trait SentryFile: Any + Send + Sync + fmt::Debug {
    fn kind(&self) -> SentryKind;

    /// Reads at most `count` bytes into `sink`: at `offset` when given, else at the object's own
    /// position, which it moves.
    fn read(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        _sink: &mut dyn Sink,
        _count: usize,
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        Err(Errno::EINVAL)
    }

    /// Writes `data`: at `offset` when given, else at the object's own position.
    fn write(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        _data: &[u8],
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        Err(Errno::EINVAL)
    }

    /// Moves the position back by `n` bytes a read gave and the application did not take.
    fn unread(&self, _n: u64) {}

    /// `lseek`, after the generic checks.
    fn seek(&self, _offset: i64, _whence: u32) -> SysResult<u64> {
        Err(Errno::ESPIPE)
    }

    /// What a wait polls.
    fn poll_source(&self) -> PollSource {
        PollSource::Always(DEFAULT_POLLMASK)
    }

    /// The events ready now, from the object's own state. `None`: poll the source.
    fn ready(&self, _events: i16) -> Option<i16> {
        None
    }

    /// A directory of a process that was reaped: a lookup below it answers `ESRCH`.
    fn gone(&self) -> bool {
        false
    }

    /// The change watch of a file with a change source (a sysctl, `mounts`, `mountinfo`): its
    /// eventfd is the poll source, and an `epoll` answers its change once.
    fn change_watch(&self) -> Option<&Arc<crate::change::ChangeWatch>> {
        None
    }

    /// An `ioctl` request the generic requests did not take.
    fn ioctl(
        &self,
        _ctx: &mut ThreadContext,
        _file: &FileRef,
        _request: u32,
        _arg: u64,
    ) -> SysResult<u64> {
        Err(Errno::ENOTTY)
    }

    /// The kernel's file has `splice_read`.
    fn gives_splice(&self) -> bool {
        false
    }

    /// The kernel's file has `splice_write`.
    fn takes_splice(&self) -> bool {
        false
    }

    /// `fsync`: 0 where the kernel's file has one, else `EINVAL`.
    fn fsync(&self) -> SysResult<()> {
        Err(Errno::EINVAL)
    }

    /// The target `/proc/<pid>/fd/<fd>` shows for the file at number `fd`.
    fn link(&self, fd: i32) -> Vec<u8> {
        format!("anon_inode:[{fd}]").into_bytes()
    }

    /// The stat of the file; an anonymous inode by default.
    fn stat(&self) -> SysResult<Stat> {
        Ok(Stat {
            mode: 0o600,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }

    /// The open file ended: its last descriptor closed.
    fn released(&self) {}

    /// The entries of a directory of the sentry's own, `.` and `..` not counted: each name and
    /// its `d_type`. `None` for a file that is no directory.
    fn list(&self, _ctx: &ThreadContext) -> Option<SysResult<Vec<Entry>>> {
        None
    }
}

/// The object of an open file the sentry serves itself.
#[derive(Debug)]
pub struct IoObject(pub Arc<dyn SentryFile>);

impl IoObject {
    pub fn ops(&self) -> &Arc<dyn SentryFile> {
        &self.0
    }
}

impl FileObject for IoObject {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn typed(self: Arc<Self>) -> crate::fs::fd::Typed {
        crate::fs::fd::Typed::Io(self)
    }

    fn stat(&self) -> SysResult<Stat> {
        self.0.stat()
    }
}

impl Drop for IoObject {
    fn drop(&mut self) {
        self.0.released();
    }
}

/// The sentry object of an open file, when it is one of the I/O calls'.
pub fn sentry_of(file: &OpenFile) -> Option<&Arc<dyn SentryFile>> {
    file.io_object().map(IoObject::ops)
}

/// The sentry object of an open file as its concrete type.
pub fn object_as<T: SentryFile>(file: &OpenFile) -> Option<&T> {
    let o = sentry_of(file)?;
    let any: &dyn Any = o.as_ref();
    any.downcast_ref::<T>()
}

/// The sentry object of an open file as a counted reference of its concrete type.
pub fn object_arc<T: SentryFile>(file: &OpenFile) -> Option<Arc<T>> {
    let o: Arc<dyn Any + Send + Sync> = Arc::clone(sentry_of(file)?) as Arc<dyn Any + Send + Sync>;
    o.downcast::<T>().ok()
}

/// The finer kind of a sentry file.
pub fn sentry_kind(file: &OpenFile) -> Option<SentryKind> {
    sentry_of(file).map(|o| o.kind())
}

/// Whether a positioned call reaches the file: a regular file, a memfd, a directory, a device, a
/// pseudo file or directory, `/proc/<pid>/mem`. Every other kind answers `ESPIPE`.
pub fn positioned(file: &OpenFile) -> bool {
    matches!(
        file.kind,
        FileKind::Regular
            | FileKind::MemFd
            | FileKind::Directory
            | FileKind::Device
            | FileKind::Pseudo
            | FileKind::PseudoDir
    )
}

/// Whether the kind has a read at all.
pub fn has_read(kind: FileKind) -> bool {
    !matches!(
        kind,
        FileKind::Epoll | FileKind::PidFd | FileKind::Namespace | FileKind::Aio
    )
}

/// Whether the kind has a write at all.
pub fn has_write(kind: FileKind) -> bool {
    !matches!(
        kind,
        FileKind::Epoll
            | FileKind::PidFd
            | FileKind::Namespace
            | FileKind::SignalFd
            | FileKind::MessageQueue
            | FileKind::FsContext
            | FileKind::TimerFd
            | FileKind::Inotify
            | FileKind::Aio
    )
}

/// Whether the kind moves data once, by I/O requests on application pages.
pub fn direct(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::Regular | FileKind::MemFd | FileKind::Fifo | FileKind::Pipe | FileKind::Socket
    )
}

/// A pipe or a FIFO.
pub fn pipe_like(kind: FileKind) -> bool {
    matches!(kind, FileKind::Pipe | FileKind::Fifo)
}

/// Whether the file is non-blocking for the tenant.
pub fn nonblocking(file: &OpenFile) -> bool {
    file.status() & O_NONBLOCK != 0
}

/// What a wait polls for a file.
pub fn poll_source(file: &OpenFile) -> PollSource {
    if let Some(fd) = file.raw() {
        return PollSource::Fd(fd);
    }
    // A message queue polls its eventfd: 0 empty, 1 with messages, `2^64 - 2` full.
    if let Some(q) = file
        .object
        .as_ref()
        .and_then(|o| o.as_any().downcast_ref::<crate::ipc::mq::MqFile>())
        && let Some(fd) = q.queue.eventfd()
    {
        return PollSource::Fd(fd.raw());
    }
    match sentry_of(file) {
        Some(o) => o.poll_source(),
        None => PollSource::Always(DEFAULT_POLLMASK),
    }
}

/// A new open file of a real descriptor that no open of a view made.
pub fn real_file(fd: HostFd, kind: FileKind, status: u32) -> FileRef {
    OpenFile::new(OpenFileInit {
        kind,
        status,
        real: Some(fd),
        path: None,
        mount: 0,
        id: FileId::default(),
        object: None,
    })
}

/// A new open file of the sentry's own.
pub fn sentry_file(
    kind: FileKind,
    status: u32,
    object: Arc<dyn SentryFile>,
    path: Option<Arc<[u8]>>,
) -> FileRef {
    OpenFile::new(OpenFileInit {
        kind,
        status,
        real: None,
        path,
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(IoObject(object))),
    })
}

/// Looks `fd` up in the calling thread's table: `EBADF` for a number not held.
pub fn lookup(ctx: &mut ThreadContext, fd: i32) -> SysResult<FileRef> {
    crate::fs::fd::file(ctx, fd)
}

/// Installs a file the call made at the lowest free number.
pub fn install(ctx: &mut ThreadContext, file: &FileRef, cloexec: bool) -> SysResult<i32> {
    crate::fs::fd::install(ctx, Arc::clone(file), 0, cloexec)
}

/// Takes `fd` back, only while it still holds `file`: another thread may have reused it.
pub fn take_back(ctx: &mut ThreadContext, fd: i32, file: &FileRef) {
    let old = crate::fs::fd::table_ref(ctx).remove_if(fd, file);
    drop(old);
}

#[cfg(test)]
#[path = "file.test.rs"]
mod tests;
