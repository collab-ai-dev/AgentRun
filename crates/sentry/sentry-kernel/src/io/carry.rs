//! Carried calls: a handler may leave its call to the thread's next enter, where the switcher
//! runs the same call on the sentry's real descriptor with the application's buffer. The call
//! comes back to the sentry when it fails past its pass, moves fewer bytes than its least, or
//! meets the placeholder; the sentry then serves it again itself.

use super::file::{nonblocking, pipe_like};
use super::user::Vectors;
use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::sys::nr;
use crate::task::thread::WORK_TRACE_MASK;

/// The pass of every error.
pub const PASS_ALL: u32 = u32::MAX;
/// The errno of `EAGAIN`, as a pass.
const PASS_EAGAIN: u32 = 11;
/// The errno of `EFAULT`, as a pass.
const PASS_EFAULT: u32 = 14;
/// A pipe or FIFO write of at most this many bytes is whole or nothing.
const PIPE_BUF: u64 = 4096;
/// An eventfd's or a timerfd's count: the bytes its read and write move.
const COUNTER_BYTES: u64 = 8;
/// The most a carried `getdents64` asks for.
const DENTS_MAX: u64 = 65_536;
/// The most a carried `getrandom` asks for.
const RANDOM_MAX: u64 = 1 << 20;

/// Whether the thread may leave a call to its next enter: no "serve it yourself", no trace, and
/// no file with `O_ASYNC` that the call's files may make signal.
fn may_carry(ctx: &ThreadContext) -> bool {
    if ctx.carry.serve_yourself || ctx.thread.work() & WORK_TRACE_MASK != 0 {
        return false;
    }
    let a = &ctx.kernel.io.asyncio;
    !a.armed() || !super::asyncio::may_signal(ctx.file_kinds, a.kinds())
}

/// Arms call `nr` with `args` (the real descriptor first) for the next enter, holding the
/// descriptor's number; false where the thread or its space may not carry it.
fn arm(ctx: &mut ThreadContext, file: &OpenFile, nr: u32, args: [u64; 6], pass: u32) -> bool {
    arm_least(ctx, file, nr, args, pass, 0)
}

/// [`arm`] with a least count: the application takes no count below it.
fn arm_least(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    nr: u32,
    args: [u64; 6],
    pass: u32,
    least: u64,
) -> bool {
    let Some(real) = file.real.as_ref() else {
        return false;
    };
    if !may_carry(ctx) || !ctx.space.arm_call(nr, args, pass, least) {
        return false;
    }
    ctx.fs.hold(real);
    ctx.carry.armed = true;
    true
}

/// Arms a call that names no descriptor of the sentry's: no number to hold.
fn arm_plain(ctx: &mut ThreadContext, nr: u32, args: [u64; 6], pass: u32) -> bool {
    if !may_carry(ctx) || !ctx.space.arm_call(nr, args, pass, 0) {
        return false;
    }
    ctx.carry.armed = true;
    true
}

/// The pass of a call that may wait: `EAGAIN` is the application's on a non-blocking file, and
/// comes back to wait in the sentry on a blocking one.
fn wait_pass(file: &OpenFile) -> u32 {
    if nonblocking(file) { PASS_EAGAIN } else { 0 }
}

/// `read`, `pread64` of one range, the call's own or a vectored call's one filled range: a
/// regular file, a memfd, a pipe or a FIFO; a socket whose read is the guest's (not positioned);
/// the 8-byte count of an eventfd or a timerfd (not positioned, a buffer of at least 8 bytes).
pub fn read(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    count: u64,
    at: Option<u64>,
) -> bool {
    let count = match file.kind {
        FileKind::Regular | FileKind::MemFd | FileKind::Pipe | FileKind::Fifo => count,
        FileKind::Socket
            if at.is_none() && count > 0 && crate::net::calls::read_is_guests(file) =>
        {
            count
        }
        FileKind::EventFd | FileKind::TimerFd if at.is_none() && count >= COUNTER_BYTES => {
            COUNTER_BYTES
        }
        _ => return false,
    };
    let Some(fd) = file.raw() else {
        return false;
    };
    let (call, args) = match at {
        None => (nr::READ, [fd as u64, buf, count, 0, 0, 0]),
        Some(o) => (nr::PREAD64, [fd as u64, buf, count, o, 0, 0]),
    };
    arm(ctx, file, call, args, wait_pass(file))
}

/// `write`, `pwrite64` of the call's own range.
pub fn write(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    count: u64,
    at: Option<u64>,
) -> bool {
    write_range(ctx, file, buf, count, at, true)
}

/// A write of one range (`own`: the call's own, else a vectored call's one filled range): a
/// regular file or a memfd whose whole write fits `RLIMIT_FSIZE`; a pipe or FIFO that is
/// non-blocking or takes at most `PIPE_BUF` bytes; a non-blocking socket whose bytes the sentry
/// need not see (pass `EAGAIN`); an eventfd's 8-byte count. A `write` of the call's own
/// non-empty range to a blocking socket whose bytes the sentry need not see goes as `sendto` with
/// `MSG_DONTWAIT | MSG_NOSIGNAL` and no address, its least count the length: the application
/// takes it only whole, and anything short or failed comes back.
fn write_range(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    count: u64,
    at: Option<u64>,
    own: bool,
) -> bool {
    if file.kind == FileKind::Socket {
        if at.is_some() {
            return false;
        }
        if !nonblocking(file) {
            return own && blocking_socket_write(ctx, file, buf, count);
        }
        if !socket_write_is_guests(file, count, 1) {
            return false;
        }
    }
    let fits = match file.kind {
        FileKind::Regular | FileKind::MemFd => {
            ctx.process.fsize_limit() == crate::task::rlimit::RLIM_INFINITY
        }
        k if pipe_like(k) => nonblocking(file) || count <= PIPE_BUF,
        FileKind::Socket => true,
        FileKind::EventFd => at.is_none() && count == COUNTER_BYTES,
        _ => false,
    };
    let Some(fd) = file.raw() else {
        return false;
    };
    if !fits {
        return false;
    }
    let (call, args) = match at {
        None => (nr::WRITE, [fd as u64, buf, count, 0, 0, 0]),
        Some(o) => (nr::PWRITE64, [fd as u64, buf, count, o, 0, 0]),
    };
    arm(ctx, file, call, args, wait_pass(file))
}

/// Whether a socket write of `total` bytes in `ranges` vectors is the guest's: some bytes, and a
/// socket whose bytes the sentry need not see.
fn socket_write_is_guests(file: &OpenFile, total: u64, ranges: usize) -> bool {
    total > 0 && crate::net::calls::write_is_guests(file, total, ranges)
}

/// `MSG_DONTWAIT`, `MSG_NOSIGNAL`.
const SEND_FLAGS: u64 = 0x40 | 0x4000;

fn blocking_socket_write(ctx: &mut ThreadContext, file: &OpenFile, buf: u64, count: u64) -> bool {
    if count == 0
        || count > crate::io::user::MAX_RW_COUNT
        || !crate::net::calls::blocking_write_goes_as_send(file, count)
    {
        return false;
    }
    let Some(fd) = file.raw() else {
        return false;
    };
    arm_least(
        ctx,
        file,
        nr::SENDTO,
        [fd as u64, buf, count, SEND_FLAGS, 0, 0],
        0,
        count,
    )
}

/// The filled ranges of a vectored call.
enum Filled {
    None,
    One(u64, u64),
    More,
}

fn filled(vectors: &Vectors) -> Filled {
    let mut it = vectors.ranges.iter().filter(|r| r.1 > 0);
    match (it.next(), it.next()) {
        (None, _) => Filled::None,
        (Some(&(base, len)), None) => Filled::One(base, len),
        _ => Filled::More,
    }
}

/// `readv`, `preadv` and their second forms: one filled range goes as the plain read of that
/// range; more go as the call itself with the application's own array, where not positioned and
/// the target is a file, a pipe or FIFO (blocking or not: a blocking one's `EAGAIN` comes back to
/// wait in the sentry, as a single read's does) or a socket whose read is the guest's.
pub fn readv(ctx: &mut ThreadContext, file: &OpenFile, vectors: &Vectors, at: Option<u64>) -> bool {
    match filled(vectors) {
        Filled::None => false,
        Filled::One(base, len) => read(ctx, file, base, len, at),
        Filled::More => {
            let goes = at.is_none()
                && match file.kind {
                    FileKind::Regular | FileKind::MemFd | FileKind::Pipe | FileKind::Fifo => true,
                    FileKind::Socket => crate::net::calls::read_is_guests(file),
                    _ => false,
                };
            goes && vectored_as_given(ctx, file, nr::READV)
        }
    }
}

/// `writev`, `pwritev` and their second forms: one filled range goes as the plain write of that
/// range; more go as the call itself with the application's own array, where not positioned, no
/// `RLIMIT_FSIZE` holds, and the target is a file or non-blocking (a socket's bytes the guest's):
/// a blocking pipe stays in the sentry until every byte is written.
pub fn writev(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    vectors: &Vectors,
    at: Option<u64>,
) -> bool {
    match filled(vectors) {
        Filled::None => false,
        Filled::One(base, len) => write_range(ctx, file, base, len, at, false),
        Filled::More => {
            if at.is_some() || ctx.process.fsize_limit() != crate::task::rlimit::RLIM_INFINITY {
                return false;
            }
            let goes = match file.kind {
                FileKind::Regular | FileKind::MemFd => true,
                k if pipe_like(k) => nonblocking(file),
                FileKind::Socket => {
                    nonblocking(file)
                        && socket_write_is_guests(file, vectors.total, vectors.ranges.len())
                }
                _ => false,
            };
            goes && vectored_as_given(ctx, file, nr::WRITEV)
        }
    }
}

/// Arms a vectored call with the application's own array: its arguments as given.
fn vectored_as_given(ctx: &mut ThreadContext, file: &OpenFile, call: u32) -> bool {
    let Some(fd) = file.raw() else {
        return false;
    };
    let (iov, count) = (ctx.arg(1), ctx.arg(2));
    arm(
        ctx,
        file,
        call,
        [fd as u64, iov, count, 0, 0, 0],
        wait_pass(file),
    )
}

/// `sendto` with no address, its flags as the guest takes them: `EAGAIN` passes.
pub fn sendto(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    len: u64,
    guest_flags: u64,
) -> bool {
    let Some(fd) = file.raw() else {
        return false;
    };
    arm(
        ctx,
        file,
        nr::SENDTO,
        [fd as u64, buf, len, guest_flags, 0, 0],
        PASS_EAGAIN,
    )
}

/// `recvfrom` with no address, its flags as the guest takes them: `EAGAIN` passes where the
/// receive does not wait.
pub fn recvfrom(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    len: u64,
    guest_flags: u64,
    passes: bool,
) -> bool {
    let Some(fd) = file.raw() else {
        return false;
    };
    let pass = if passes { PASS_EAGAIN } else { 0 };
    arm(
        ctx,
        file,
        nr::RECVFROM,
        [fd as u64, buf, len, guest_flags, 0, 0],
        pass,
    )
}

/// `fstat` of a real descriptor that is no `O_PATH` one, outside a child user namespace (whose
/// IDs the sentry maps): every error passes.
pub fn fstat(ctx: &mut ThreadContext, file: &OpenFile, buf: u64) -> bool {
    if file.is_path() || ctx.thread.creds.in_child_userns() {
        return false;
    }
    let Some(fd) = file.raw() else {
        return false;
    };
    arm(ctx, file, nr::FSTAT, [fd as u64, buf, 0, 0, 0, 0], PASS_ALL)
}

/// `getdents64` of a real directory into a buffer the application may write whole: every error
/// passes. The count is cut to 64 KiB; one above `INT_MAX` goes as 0, which takes no entry, as
/// the kernel's signed count takes none.
pub fn getdents64(ctx: &mut ThreadContext, file: &OpenFile, buf: u64, count: u64) -> bool {
    if file.kind != FileKind::Directory || file.is_path() {
        return false;
    }
    let Some(fd) = file.raw() else {
        return false;
    };
    let count = if count > i32::MAX as u64 { 0 } else { count };
    let Some(end) = buf.checked_add(count) else {
        return false;
    };
    if !ctx.process.mm.map.get().lock().writable(buf, end) {
        return false;
    }
    arm(
        ctx,
        file,
        nr::GETDENTS64,
        [fd as u64, buf, count.min(DENTS_MAX), 0, 0, 0],
        PASS_ALL,
    )
}

/// `getrandom` of some bytes: every error passes. The count is cut to 1 MiB.
pub fn getrandom(ctx: &mut ThreadContext, buf: u64, count: u64, flags: u32) -> bool {
    count > 0
        && arm_plain(
            ctx,
            nr::GETRANDOM,
            [buf, count.min(RANDOM_MAX), u64::from(flags), 0, 0, 0],
            PASS_ALL,
        )
}

/// `mincore` of a mapped range: only the guest kernel knows which pages are resident. A vector
/// the application cannot write is the call's own `EFAULT`.
pub fn mincore(ctx: &mut ThreadContext, addr: u64, len: u64, vec: u64) -> bool {
    arm_plain(ctx, nr::MINCORE, [addr, len, vec, 0, 0, 0], PASS_EFAULT)
}

/// `lseek` of a real file that is no pipe, FIFO or socket: every error passes.
pub fn lseek(ctx: &mut ThreadContext, file: &OpenFile, offset: u64, whence: u32) -> bool {
    if !matches!(
        file.kind,
        FileKind::Regular | FileKind::MemFd | FileKind::Directory
    ) {
        return false;
    }
    let Some(fd) = file.raw() else {
        return false;
    };
    arm(
        ctx,
        file,
        nr::LSEEK,
        [fd as u64, offset, u64::from(whence), 0, 0, 0],
        PASS_ALL,
    )
}

#[cfg(test)]
#[path = "carry.test.rs"]
mod tests;
