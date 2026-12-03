//! Carried calls: a handler may leave its call to the thread's next enter, where the switcher
//! runs the same call on the sentry's real descriptor with the application's buffer. The call
//! comes back to the sentry when it fails past its pass, moves fewer bytes than its least, or
//! meets the placeholder; the sentry then serves it again itself.

use super::file::{nonblocking, pipe_like};
use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::sys::nr;
use crate::task::thread::WORK_TRACE_MASK;

/// The pass of every error.
pub const PASS_ALL: u32 = u32::MAX;
/// The errno of `EAGAIN`, as a pass.
const PASS_EAGAIN: u32 = 11;
/// A pipe or FIFO write of at most this many bytes is whole or nothing.
const PIPE_BUF: u64 = 4096;

/// Whether the thread may leave a call on `file` to its next enter: no "serve it yourself", no
/// trace, and no file with `O_ASYNC` whose kinds the call's files meet.
fn may_carry(ctx: &ThreadContext) -> bool {
    if ctx.carry.serve_yourself || ctx.thread.work() & WORK_TRACE_MASK != 0 {
        return false;
    }
    let a = &ctx.kernel.io.asyncio;
    !a.armed() || ctx.file_kinds & a.kinds() == 0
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

/// `read`, `pread64` of one range, the call's own: a regular file, a memfd, a pipe or a FIFO.
pub fn read(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    count: u64,
    at: Option<u64>,
) -> bool {
    if !matches!(
        file.kind,
        FileKind::Regular | FileKind::MemFd | FileKind::Pipe | FileKind::Fifo
    ) {
        return false;
    }
    let Some(fd) = file.raw() else {
        return false;
    };
    let pass = if nonblocking(file) { PASS_EAGAIN } else { 0 };
    let (call, args) = match at {
        None => (nr::READ, [fd as u64, buf, count, 0, 0, 0]),
        Some(o) => (nr::PREAD64, [fd as u64, buf, count, o, 0, 0]),
    };
    arm(ctx, file, call, args, pass)
}

/// `write`, `pwrite64` of one range: a regular file or a memfd whose whole write fits
/// `RLIMIT_FSIZE`, or a pipe or FIFO that is non-blocking or takes at most `PIPE_BUF` bytes. A
/// `write` of one non-empty range to a blocking socket whose bytes the sentry need not see goes
/// as `sendto` with `MSG_DONTWAIT | MSG_NOSIGNAL` and no address, its least count the length: the
/// application takes it only whole, and anything short or failed comes back.
pub fn write(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    buf: u64,
    count: u64,
    at: Option<u64>,
) -> bool {
    if file.kind == FileKind::Socket {
        return at.is_none() && blocking_socket_write(ctx, file, buf, count);
    }
    let fits = match file.kind {
        FileKind::Regular | FileKind::MemFd => {
            ctx.process.fsize_limit() == crate::task::rlimit::RLIM_INFINITY
        }
        k if pipe_like(k) => nonblocking(file) || count <= PIPE_BUF,
        _ => false,
    };
    let Some(fd) = file.raw() else {
        return false;
    };
    if !fits {
        return false;
    }
    let pass = if nonblocking(file) { PASS_EAGAIN } else { 0 };
    let (call, args) = match at {
        None => (nr::WRITE, [fd as u64, buf, count, 0, 0, 0]),
        Some(o) => (nr::PWRITE64, [fd as u64, buf, count, o, 0, 0]),
    };
    arm(ctx, file, call, args, pass)
}

/// `MSG_DONTWAIT`, `MSG_NOSIGNAL`.
const SEND_FLAGS: u64 = 0x40 | 0x4000;

fn blocking_socket_write(ctx: &mut ThreadContext, file: &OpenFile, buf: u64, count: u64) -> bool {
    if count == 0
        || nonblocking(file)
        || count > crate::io::user::MAX_RW_COUNT
        || crate::net::calls::write_needs_send(file)
        || crate::net::calls::write_too_long(file, count)
        || crate::net::calls::write_is_one_message(file, count, 1)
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
