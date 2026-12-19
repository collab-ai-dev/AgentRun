//! `read`, `write` and their vectored and positioned forms, and `lseek`.
//!
//! Every call makes the kernel's checks in the kernel's order, from the registers and the file's
//! status alone ([`checks`]), then moves its data by the file's kind:
//!
//! 1. **Direct kinds** (regular, memfd, pipe, FIFO, socket) move data once, by `IO` requests on
//!    application pages: at most 64 ranges and 1 MiB a request. A blocking descriptor whose
//!    request answers `EAGAIN` waits for readiness (the real descriptor is always non-blocking).
//! 2. **eventfd and timerfd** move their 8-byte count through the sentry.
//! 3. **Every other kind** copies through the thread's buffer in pieces of 1 MiB.

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    BufSink, Device, FileRef, O_APPEND, SentryKind, SliceSink, direct as direct_kind, has_read,
    has_write, lookup, nonblocking, pipe_like, positioned, sentry_kind, sentry_of,
};
use crate::io::sig::raise_thread;
use crate::io::user::{MAX_RW_COUNT, Vectors, check_range, read_vectors};
use crate::platform::{Errno, POLLERR, POLLIN, POLLOUT, SysResult};
use crate::signals::{SIGKILL, SIGPIPE, SIGXFSZ};
use crate::sys::{CallTable, nr};
use crate::task::pending::bit;
use crate::task::rlimit::RLIM_INFINITY;
use crate::wait::{Deadline, WaitEnd, Watch};
use agentrun_aspace_sys::abi::{
    IO_MAX_BYTES, IO_MAX_RANGES, IO_PREAD, IO_PWRITE, IO_READ, IO_WRITE,
};

/// A copy piece: 1 MiB.
pub const PIECE: usize = 1 << 20;
/// `PIPE_BUF`: a pipe write of at most this many bytes is whole or nothing.
pub const PIPE_BUF: u64 = 4096;
/// A thread's copy buffer that grew past this is dropped after the call.
pub const KEPT_BUFFER: usize = PIECE;
/// A sentry file's read into one range up to this many bytes goes through the stack.
pub const SMALL_READ: usize = 256;

pub const SEEK_SET: u32 = 0;
pub const SEEK_CUR: u32 = 1;
pub const SEEK_END: u32 = 2;
pub const SEEK_DATA: u32 = 3;
pub const SEEK_HOLE: u32 = 4;

/// The flags of `preadv2` and `pwritev2` the sentry serves.
pub const RWF_HIPRI: u32 = 1;
pub const RWF_DSYNC: u32 = 2;
pub const RWF_SYNC: u32 = 4;

/// Registers the read and write family and `lseek`.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::READ, sys_read);
    table.handle(nr::WRITE, sys_write);
    table.handle(nr::PREAD64, sys_pread64);
    table.handle(nr::PWRITE64, sys_pwrite64);
    table.handle(nr::READV, sys_readv);
    table.handle(nr::WRITEV, sys_writev);
    table.handle(nr::PREADV, sys_preadv);
    table.handle(nr::PWRITEV, sys_pwritev);
    table.handle(nr::PREADV2, sys_preadv2);
    table.handle(nr::PWRITEV2, sys_pwritev2);
    table.handle(nr::LSEEK, sys_lseek);
}

/// Which way a call moves data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Read,
    Write,
}

/// Steps 2 to 5 of the checks before a byte moves: the descriptor (`EBADF`); for a positioned
/// call an `O_PATH` descriptor (`EBADF`) and then a file with no position (`ESPIPE`), before the
/// access mode; the access mode (`EBADF`); a kind with no such operation (`EINVAL`).
pub fn checks(ctx: &mut ThreadContext, fd: i32, dir: Dir, at: bool) -> SysResult<FileRef> {
    let file = lookup(ctx, fd)?;
    if at {
        if file.is_path() {
            return Err(Errno::EBADF);
        }
        if !positioned(&file) {
            return Err(Errno::ESPIPE);
        }
    }
    let allowed = match dir {
        Dir::Read => file.readable(),
        Dir::Write => file.writable(),
    };
    if !allowed {
        return Err(Errno::EBADF);
    }
    let has = match dir {
        Dir::Read => has_read(file.kind),
        Dir::Write => has_write(file.kind),
    };
    if !has {
        return Err(Errno::EINVAL);
    }
    Ok(file)
}

/// Step 7: a positioned call whose offset plus count passes `i64::MAX` answers `EINVAL`, except
/// on `/proc/<pid>/mem`.
fn check_end(file: &OpenFile, offset: u64, count: u64) -> SysResult<()> {
    if sentry_kind(file) == Some(SentryKind::ProcMem) {
        return Ok(());
    }
    match offset.checked_add(count) {
        Some(end) if end <= i64::MAX as u64 => Ok(()),
        _ => Err(Errno::EINVAL),
    }
}

fn sys_read(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let file = checks(ctx, fd, Dir::Read, false)?;
    check_range(buf, count)?;
    crate::fs::slots::at_file_call(ctx, fd, &file);
    if super::carry::read(ctx, &file, buf, count, None) {
        return Ok(0);
    }
    let count = count.min(MAX_RW_COUNT);
    read_file(ctx, &file, &Vectors::one(buf, count), None)
}

fn sys_write(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let file = checks(ctx, fd, Dir::Write, false)?;
    check_range(buf, count)?;
    if sentry_kind(&file) == Some(SentryKind::Device(Device::Null)) {
        crate::fs::slots::at_sink_write(ctx, fd, &file);
    }
    if super::carry::write(ctx, &file, buf, count, None) {
        return Ok(0);
    }
    let count = count.min(MAX_RW_COUNT);
    write_file(ctx, &file, &Vectors::one(buf, count), None)
}

fn sys_pread64(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count, offset) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg(3));
    if (offset as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    let file = checks(ctx, fd, Dir::Read, true)?;
    check_range(buf, count)?;
    check_end(&file, offset, count)?;
    crate::fs::slots::at_file_call(ctx, fd, &file);
    if super::carry::read(ctx, &file, buf, count, Some(offset)) {
        return Ok(0);
    }
    let count = count.min(MAX_RW_COUNT);
    read_file(ctx, &file, &Vectors::one(buf, count), Some(offset))
}

fn sys_pwrite64(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count, offset) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg(3));
    if (offset as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    let file = checks(ctx, fd, Dir::Write, true)?;
    check_range(buf, count)?;
    check_end(&file, offset, count)?;
    if super::carry::write(ctx, &file, buf, count, Some(offset)) {
        return Ok(0);
    }
    let count = count.min(MAX_RW_COUNT);
    write_file(ctx, &file, &Vectors::one(buf, count), Some(offset))
}

/// The common part of the vectored calls: steps 2 to 5, the array, step 7 against the total.
/// `None` for an array with no bytes, which answers 0 and moves nothing.
fn vectored(
    ctx: &mut ThreadContext,
    dir: Dir,
    offset: Option<u64>,
) -> SysResult<Option<(FileRef, Vectors)>> {
    let (fd, iov, count) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let file = checks(ctx, fd, dir, offset.is_some())?;
    let vectors = read_vectors(ctx, iov, count)?;
    if let Some(o) = offset {
        check_end(&file, o, vectors.total)?;
    }
    if vectors.total == 0 {
        return Ok(None);
    }
    Ok(Some((file, vectors)))
}

fn sys_readv(ctx: &mut ThreadContext) -> SysResult<u64> {
    match vectored(ctx, Dir::Read, None)? {
        Some((file, v)) if super::carry::readv(ctx, &file, &v, None) => Ok(0),
        Some((file, v)) => read_file(ctx, &file, &v, None),
        None => Ok(0),
    }
}

fn sys_writev(ctx: &mut ThreadContext) -> SysResult<u64> {
    match vectored(ctx, Dir::Write, None)? {
        Some((file, v)) if super::carry::writev(ctx, &file, &v, None) => Ok(0),
        Some((file, v)) => write_file(ctx, &file, &v, None),
        None => Ok(0),
    }
}

fn sys_preadv(ctx: &mut ThreadContext) -> SysResult<u64> {
    let offset = ctx.arg(3);
    if (offset as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    match vectored(ctx, Dir::Read, Some(offset))? {
        Some((file, v)) if super::carry::readv(ctx, &file, &v, Some(offset)) => Ok(0),
        Some((file, v)) => read_file(ctx, &file, &v, Some(offset)),
        None => Ok(0),
    }
}

fn sys_pwritev(ctx: &mut ThreadContext) -> SysResult<u64> {
    let offset = ctx.arg(3);
    if (offset as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    match vectored(ctx, Dir::Write, Some(offset))? {
        Some((file, v)) if super::carry::writev(ctx, &file, &v, Some(offset)) => Ok(0),
        Some((file, v)) => write_file(ctx, &file, &v, Some(offset)),
        None => Ok(0),
    }
}

/// The offset of `preadv2` and `pwritev2`: below -1 `EINVAL` before the descriptor; -1 is the
/// file's position.
fn offset2(ctx: &ThreadContext) -> SysResult<Option<u64>> {
    match ctx.arg(3) as i64 {
        -1 => Ok(None),
        o if o < -1 => Err(Errno::EINVAL),
        o => Ok(Some(o as u64)),
    }
}

/// Flags beyond `RWF_HIPRI`, `RWF_DSYNC` and `RWF_SYNC` answer `EOPNOTSUPP` after every other
/// check, and an array with no bytes answers 0 before them.
fn flags2(ctx: &ThreadContext) -> SysResult<u32> {
    let flags = ctx.arg(5);
    if flags & !u64::from(RWF_HIPRI | RWF_DSYNC | RWF_SYNC) != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    Ok(flags as u32)
}

fn sys_preadv2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let offset = offset2(ctx)?;
    let Some((file, v)) = vectored(ctx, Dir::Read, offset)? else {
        return Ok(0);
    };
    flags2(ctx)?;
    read_file(ctx, &file, &v, offset)
}

fn sys_pwritev2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let offset = offset2(ctx)?;
    let Some((file, v)) = vectored(ctx, Dir::Write, offset)? else {
        return Ok(0);
    };
    let flags = flags2(ctx)?;
    let n = write_file(ctx, &file, &v, offset)?;
    if n > 0
        && flags & (RWF_DSYNC | RWF_SYNC) != 0
        && let (Some(fd), FileKind::Regular | FileKind::MemFd) = (file.raw(), file.kind)
    {
        ctx.kernel.host().io_fsync(fd, flags & RWF_SYNC == 0)?;
    }
    Ok(n)
}

/// Whether a fatal signal waits: `SIGKILL`, or the process's end. A long transfer stops at one
/// between two pieces, with the bytes that moved.
pub fn fatal_pending(ctx: &ThreadContext) -> bool {
    let pending = ctx.thread.signals.pending.set() | ctx.process.signals.pending.set();
    if pending & bit(SIGKILL) != 0 {
        return true;
    }
    ctx.process.attention() && ctx.process.state.lock().exiting.is_some()
}

thread_local! {
    /// The poll list of the thread's blocking waits, kept between them.
    static WAIT_LIST: std::cell::Cell<Vec<crate::platform::PollEntry>> =
        const { std::cell::Cell::new(Vec::new()) };
}

/// The kept list's room: eight entries make 64 bytes, an allocation on a line of its own, which
/// no other thread's small allocation shares.
const WAIT_LIST_ROOM: usize = 8;

/// Waits until real descriptor `fd` is ready for `events`, the deadline passes (`EAGAIN`) or
/// the thread is interrupted (`ERESTARTSYS`).
pub fn wait_fd(
    ctx: &ThreadContext,
    fd: i32,
    events: i16,
    deadline: Option<Deadline>,
) -> SysResult<()> {
    wait_fd_events(ctx, fd, events, deadline).map(|_| ())
}

/// [`wait_fd`], answering the events the poll that ended the wait reported: `POLLERR`, `POLLHUP`
/// and `POLLNVAL` among them, whatever `events` asked.
fn wait_fd_events(
    ctx: &ThreadContext,
    fd: i32,
    events: i16,
    deadline: Option<Deadline>,
) -> SysResult<i16> {
    // The thread's kept list: a nested wait, if one ever came, would take an empty one.
    let mut fds = WAIT_LIST.take();
    fds.clear();
    fds.reserve(WAIT_LIST_ROOM);
    fds.push(crate::platform::PollEntry {
        fd,
        events,
        revents: 0,
    });
    let answer =
        ctx.thread
            .block_until(ctx.kernel.host(), deadline, Watch::Fds(&mut fds), |seen| {
                seen.first().map(|e| e.revents).filter(|&r| r != 0)
            });
    WAIT_LIST.set(fds);
    match answer {
        Ok(revents) => Ok(revents),
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
        Err(WaitEnd::Timeout) => Err(Errno::EAGAIN),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

/// The answer that stands for the first request of a redo: a carried call's error or count.
fn standing(ctx: &mut ThreadContext) -> Option<SysResult<u64>> {
    if let Some(e) = ctx.carry.standing_error.take() {
        return Some(Err(e));
    }
    ctx.carry.standing_count.take().map(Ok)
}

/// Reads into the vectors from `file`, at `offset` when given.
pub fn read_file(
    ctx: &mut ThreadContext,
    file: &FileRef,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    match file.kind {
        FileKind::Directory => Err(Errno::EISDIR),
        FileKind::MessageQueue => crate::ipc::mq::read_status(ctx, file, vectors),
        // A message that one request of the guest would cut.
        FileKind::Socket
            if crate::net::calls::write_is_one_message(
                file,
                vectors.total,
                vectors.ranges.len(),
            ) =>
        {
            crate::net::calls::read_as_recv(ctx, file, &vectors.ranges, vectors.total)
        }
        k if direct_kind(k) => direct(ctx, file, Dir::Read, vectors, offset),
        FileKind::EventFd | FileKind::TimerFd => counter_read(ctx, file, vectors),
        _ if file.real.is_some() => real_copy_read(ctx, file, vectors, offset),
        _ => sentry_read(ctx, file, vectors, offset),
    }
}

/// Writes the vectors to `file`, at `offset` when given.
pub fn write_file(
    ctx: &mut ThreadContext,
    file: &FileRef,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    match file.kind {
        FileKind::Directory => Err(Errno::EISDIR),
        FileKind::Socket if crate::net::calls::write_too_long(file, vectors.total) => {
            Err(Errno::EMSGSIZE)
        }
        // A socket the sentry must see the bytes of (a netlink rewrite, a credential token), or a
        // message that one request of the guest would split.
        FileKind::Socket
            if crate::net::calls::write_needs_send(file)
                || crate::net::calls::write_is_one_message(
                    file,
                    vectors.total,
                    vectors.ranges.len(),
                ) =>
        {
            crate::net::calls::write_as_send(ctx, file, vectors.ranges.clone())
        }
        k if direct_kind(k) => direct(ctx, file, Dir::Write, vectors, offset),
        FileKind::EventFd => counter_write(ctx, file, vectors),
        _ if file.real.is_some() => real_copy_write(ctx, file, vectors, offset),
        _ => sentry_write(ctx, file, vectors, offset),
    }
}

/// The part of a write to a regular file or a memfd that `RLIMIT_FSIZE` lets through. A write
/// at or past the limit raises `SIGXFSZ` and answers `EFBIG`; one that crosses it is cut.
pub fn fsize_allowed(
    ctx: &ThreadContext,
    f: &OpenFile,
    offset: Option<u64>,
    total: u64,
) -> SysResult<u64> {
    let limit = ctx.process.fsize_limit();
    let Some(fd) = f.raw() else {
        return Ok(total);
    };
    if limit == RLIM_INFINITY
        || total == 0
        || !matches!(f.kind, FileKind::Regular | FileKind::MemFd)
    {
        return Ok(total);
    }
    let host = ctx.kernel.host();
    let pos = if f.status() & O_APPEND != 0 {
        host.io_size(fd)?
    } else if let Some(o) = offset {
        o
    } else {
        host.io_lseek(fd, 0, SEEK_CUR)?
    };
    if pos >= limit {
        raise_thread(ctx, SIGXFSZ);
        return Err(Errno::EFBIG);
    }
    Ok(total.min(limit - pos))
}

/// A direct kind: I/O requests on application pages, looping as the kind's rule says.
fn direct(
    ctx: &mut ThreadContext,
    f: &OpenFile,
    dir: Dir,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    let Some(fd) = f.raw() else {
        return Err(Errno::EBADF);
    };
    let kind = f.kind;
    let file_kind = matches!(kind, FileKind::Regular | FileKind::MemFd);
    let allowed = match dir {
        Dir::Read => vectors.total,
        Dir::Write => fsize_allowed(ctx, f, offset, vectors.total)?,
    };
    let op = match (dir, offset.is_some()) {
        (Dir::Read, false) => IO_READ,
        (Dir::Read, true) => IO_PREAD,
        (Dir::Write, false) => IO_WRITE,
        (Dir::Write, true) => IO_PWRITE,
    };
    let poll_for = match dir {
        Dir::Read => POLLIN,
        Dir::Write => POLLOUT,
    };
    let nonblocking = nonblocking(f);
    // A socket's wait ends at its receive or send timeout (`EAGAIN`), read at the first wait.
    let deadline_of = |ctx: &ThreadContext| {
        let timeout = if kind == FileKind::Socket {
            crate::net::tokens::socket_of(f).and_then(|s| match dir {
                Dir::Read => s.rcvtimeo(),
                Dir::Write => s.sndtimeo(),
            })
        } else {
            None
        };
        match timeout {
            None => None,
            Some(crate::net::Timeout::Now) => Some(Deadline {
                at_ns: 0,
                slack: false,
            }),
            Some(crate::net::Timeout::After(ns)) => Some(Deadline {
                at_ns: crate::platform::monotonic_ns(&**ctx.kernel.host()).saturating_add(ns),
                slack: false,
            }),
        }
    };
    let mut deadline = None;
    let base = offset.unwrap_or(0);
    let mut first = standing(ctx);
    let mut done = 0u64;
    // A request that fits one window with no empty vector goes as given; any other is cut into
    // a list kept across the loop.
    let as_given = allowed == vectors.total
        && vectors.total <= IO_MAX_BYTES
        && vectors.ranges.len() <= IO_MAX_RANGES
        && vectors.ranges.iter().all(|r| r.1 > 0);
    let mut batch: Vec<(u64, u64)> = Vec::new();
    loop {
        let window: &[(u64, u64)] = if as_given && done == 0 {
            &vectors.ranges
        } else {
            batch.clear();
            batch.extend(vectors.window_iter(
                done,
                IO_MAX_BYTES.min(allowed - done),
                IO_MAX_RANGES,
            ));
            &batch
        };
        let want: u64 = window.iter().map(|r| r.1).sum();
        let answer = match first.take() {
            Some(a) => a,
            // A positioned request names its offset; any other names 0.
            None => ctx
                .space
                .io(op, fd, window, offset.map_or(0, |_| base + done)),
        };
        match answer {
            Ok(0) if want > 0 && dir == Dir::Read => break,
            Ok(n) => {
                done += n;
                if done >= allowed {
                    break;
                }
                // A short read ends; a short write ends on a file, and after one request on a
                // non-blocking target. A blocking pipe or socket write goes on until done.
                let ends = match dir {
                    Dir::Read => n < want,
                    Dir::Write => (file_kind && n < want) || (nonblocking && !file_kind),
                };
                if ends || fatal_pending(ctx) {
                    break;
                }
                // A socket write that moved bytes looks at its socket before it goes on: an
                // error there stays for the next call.
                if kind == FileKind::Socket && dir == Dir::Write && socket_failed(ctx, fd) {
                    break;
                }
            }
            Err(e) if e == Errno::EAGAIN && !nonblocking => {
                if done > 0 && dir == Dir::Read {
                    break;
                }
                if deadline.is_none() {
                    deadline = Some(deadline_of(ctx));
                }
                match wait_fd_events(ctx, fd, poll_for, deadline.flatten()) {
                    // A socket write that moved bytes and then waited for room looks again
                    // before its next request: an error that came in the wait (a reset) stays for
                    // the next call. The poll that ended the wait already answered the look.
                    Ok(revents)
                        if done > 0
                            && kind == FileKind::Socket
                            && dir == Dir::Write
                            && revents & POLLERR != 0 =>
                    {
                        break;
                    }
                    Ok(_) => {}
                    Err(w) => return if done > 0 { Ok(done) } else { Err(w) },
                }
            }
            Err(e) if e == Errno::EPIPE && dir == Dir::Write => {
                if pipe_like(kind) || done == 0 {
                    raise_thread(ctx, SIGPIPE);
                }
                return if done > 0 { Ok(done) } else { Err(e) };
            }
            Err(e) => return if done > 0 { Ok(done) } else { Err(e) },
        }
        if want == 0 {
            break;
        }
    }
    Ok(done)
}

/// Whether a socket reports an error now: one poll that does not wait.
fn socket_failed(ctx: &ThreadContext, fd: i32) -> bool {
    let mut e = [crate::platform::PollEntry {
        fd,
        events: POLLOUT,
        revents: 0,
    }];
    ctx.kernel.host().poll(&mut e, Some(0)).is_ok() && e[0].revents & POLLERR != 0
}

/// An eventfd's or a timerfd's 8-byte count, through the sentry: a buffer below 8 bytes is the
/// guest's `EINVAL`; a blocking descriptor waits.
fn counter_read(ctx: &mut ThreadContext, f: &OpenFile, vectors: &Vectors) -> SysResult<u64> {
    let Some(fd) = f.raw() else {
        return Err(Errno::EBADF);
    };
    if let Some(answer) = counter_carried(ctx, f) {
        return answer;
    }
    if vectors.total < 8 {
        return Err(Errno::EINVAL);
    }
    let mut count = [0u8; 8];
    loop {
        match ctx.kernel.host().io_read(fd, &mut count, None) {
            Ok(_) => break,
            Err(e) if e == Errno::EAGAIN && !nonblocking(f) => {
                wait_fd(ctx, fd, POLLIN, None)?;
            }
            Err(e) => return Err(e),
        }
    }
    vectors.scatter(ctx, 0, &count)?;
    Ok(8)
}

/// An eventfd's write of its 8-byte count.
fn counter_write(ctx: &mut ThreadContext, f: &OpenFile, vectors: &Vectors) -> SysResult<u64> {
    let Some(fd) = f.raw() else {
        return Err(Errno::EBADF);
    };
    if let Some(answer) = counter_carried(ctx, f) {
        return answer;
    }
    // A write of an eventfd is its 8-byte count alone, as the guest kernel takes it.
    if vectors.total != 8 {
        return Err(Errno::EINVAL);
    }
    let mut buf = Vec::with_capacity(8);
    vectors.gather(ctx, 0, 8, &mut buf)?;
    if buf.len() < 8 {
        return Err(Errno::EFAULT);
    }
    loop {
        match ctx.kernel.host().io_write(fd, &buf, None) {
            Ok(_) => return Ok(8),
            Err(e) if e == Errno::EAGAIN && !nonblocking(f) => {
                wait_fd(ctx, fd, POLLOUT, None)?;
            }
            Err(e) => return Err(e),
        }
    }
}

/// The answer of a carried count's call: its error is final, except `EAGAIN` on a blocking
/// descriptor, which waits in the sentry.
fn counter_carried(ctx: &mut ThreadContext, f: &OpenFile) -> Option<SysResult<u64>> {
    match standing(ctx)? {
        Err(e) if e == Errno::EAGAIN && !nonblocking(f) => None,
        answer => Some(answer),
    }
}

/// Takes the thread's copy buffer for a call.
fn take_buffer(ctx: &mut ThreadContext) -> Vec<u8> {
    std::mem::take(&mut ctx.buf)
}

/// Gives the buffer back; one that grew past 1 MiB is dropped.
fn give_buffer(ctx: &mut ThreadContext, mut buf: Vec<u8>) {
    if buf.capacity() > KEPT_BUFFER {
        return;
    }
    buf.clear();
    ctx.buf = buf;
}

/// Another real kind (an inotify instance, a device of a view): copied in pieces of 1 MiB; a
/// blocking empty read waits.
fn real_copy_read(
    ctx: &mut ThreadContext,
    f: &OpenFile,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    let Some(fd) = f.raw() else {
        return Err(Errno::EBADF);
    };
    let mut buf = take_buffer(ctx);
    let want = (vectors.total as usize).min(PIECE);
    buf.resize(want, 0);
    let answer = loop {
        match ctx.kernel.host().io_read(fd, &mut buf, offset) {
            Err(e) if e == Errno::EAGAIN && !nonblocking(f) => {
                if let Err(w) = wait_fd(ctx, fd, POLLIN, None) {
                    break Err(w);
                }
            }
            other => break other,
        }
    };
    let answer = match answer {
        Ok(n) => vectors.scatter(ctx, 0, &buf[..n]).map(|w| w as u64),
        Err(e) => Err(e),
    };
    give_buffer(ctx, buf);
    answer
}

fn real_copy_write(
    ctx: &mut ThreadContext,
    f: &OpenFile,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    let Some(fd) = f.raw() else {
        return Err(Errno::EBADF);
    };
    let mut buf = take_buffer(ctx);
    let answer = match vectors.gather(ctx, 0, PIECE, &mut buf) {
        Ok(_) => ctx
            .kernel
            .host()
            .io_write(fd, &buf, offset)
            .map(|n| n as u64),
        Err(e) => Err(e),
    };
    give_buffer(ctx, buf);
    answer
}

/// Whether a read of a sentry kind loops past its first piece: the devices that fill the whole
/// count.
fn fills_whole(kind: Option<SentryKind>) -> bool {
    matches!(
        kind,
        Some(SentryKind::Device(
            Device::Zero | Device::Full | Device::Random | Device::Urandom
        ))
    )
}

/// A sentry file's read: copied through the thread's buffer in pieces of 1 MiB.
fn sentry_read(
    ctx: &mut ThreadContext,
    f: &OpenFile,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    let Some(object) = sentry_of(f) else {
        return Err(Errno::EINVAL);
    };
    // One small range: through the stack, and the zero devices with no read at all.
    if let [(addr, len)] = *vectors.ranges
        && len as usize <= SMALL_READ
    {
        let len = len as usize;
        let mut stack = [0u8; SMALL_READ];
        let zeros = matches!(
            object.kind(),
            SentryKind::Device(Device::Zero | Device::Full)
        );
        let n = if zeros {
            len
        } else {
            let mut sink = SliceSink {
                buf: &mut stack[..len],
                len: 0,
            };
            object.read(ctx, f, &mut sink, len, offset)?
        };
        return match crate::io::user::write(ctx, addr, &stack[..n]) {
            Ok(()) => Ok(n as u64),
            Err(e) => {
                if offset.is_none() {
                    object.unread(n as u64);
                }
                Err(e)
            }
        };
    }
    let loops = fills_whole(Some(object.kind()));
    let mut buf = take_buffer(ctx);
    let mut done = 0u64;
    let answer = loop {
        let want = ((vectors.total - done) as usize).min(PIECE);
        buf.clear();
        let mut sink = BufSink {
            buf: &mut buf,
            limit: want,
        };
        let n = match object.read(ctx, f, &mut sink, want, offset.map(|o| o + done)) {
            Ok(n) => n,
            Err(e) => break if done > 0 { Ok(done) } else { Err(e) },
        };
        let wrote = match vectors.scatter(ctx, done, &buf[..n]) {
            Ok(w) => w,
            Err(e) => {
                if offset.is_none() {
                    object.unread(n as u64);
                }
                break if done > 0 { Ok(done) } else { Err(e) };
            }
        };
        if wrote < n && offset.is_none() {
            object.unread((n - wrote) as u64);
        }
        done += wrote as u64;
        if !loops || wrote < want || n == 0 || done >= vectors.total || fatal_pending(ctx) {
            break Ok(done);
        }
    };
    give_buffer(ctx, buf);
    answer
}

/// A sentry file's write: `/dev/null` and `/dev/zero` take the count and read no byte; any other
/// copies through the thread's buffer in pieces of 1 MiB, until a short piece, or after one
/// piece on a non-blocking file.
fn sentry_write(
    ctx: &mut ThreadContext,
    f: &OpenFile,
    vectors: &Vectors,
    offset: Option<u64>,
) -> SysResult<u64> {
    let Some(object) = sentry_of(f) else {
        return Err(Errno::EINVAL);
    };
    if matches!(
        object.kind(),
        SentryKind::Device(Device::Null | Device::Zero)
    ) {
        return Ok(vectors.total);
    }
    let mut buf = take_buffer(ctx);
    let mut done = 0u64;
    let answer = loop {
        let got = match vectors.gather(ctx, done, PIECE, &mut buf) {
            Ok(n) => n,
            Err(e) => break if done > 0 { Ok(done) } else { Err(e) },
        };
        let n = match object.write(ctx, f, &buf[..got], offset.map(|o| o + done)) {
            Ok(n) => n,
            Err(e) => break if done > 0 { Ok(done) } else { Err(e) },
        };
        done += n as u64;
        if n < got || done >= vectors.total || nonblocking(f) || fatal_pending(ctx) {
            break Ok(done);
        }
    };
    give_buffer(ctx, buf);
    answer
}

fn sys_lseek(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, offset, whence) = (ctx.arg_i32(0), ctx.arg(1) as i64, ctx.arg_u32(2));
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if whence > SEEK_HOLE {
        return Err(Errno::EINVAL);
    }
    crate::fs::slots::at_file_call(ctx, fd, &file);
    if super::carry::lseek(ctx, &file, offset as u64, whence) {
        return Ok(0);
    }
    seek(ctx, &file, offset, whence)
}

/// `lseek` of a file, after the generic checks.
pub fn seek(ctx: &ThreadContext, f: &OpenFile, offset: i64, whence: u32) -> SysResult<u64> {
    match f.kind {
        k if pipe_like(k) || k == FileKind::Socket || k == FileKind::Terminal => Err(Errno::ESPIPE),
        FileKind::PidFd | FileKind::Namespace | FileKind::MessageQueue | FileKind::FsContext => {
            Err(Errno::ESPIPE)
        }
        FileKind::Device | FileKind::Epoll | FileKind::SignalFd => Ok(0),
        FileKind::PathOnly => Err(Errno::EBADF),
        _ => match (f.raw(), sentry_of(f)) {
            (Some(fd), _) => ctx.kernel.host().io_lseek(fd, offset, whence),
            (None, Some(o)) => o.seek(offset, whence),
            (None, None) => Err(Errno::ESPIPE),
        },
    }
}

#[cfg(test)]
#[path = "rw.test.rs"]
mod tests;
