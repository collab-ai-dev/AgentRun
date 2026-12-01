//! Timerfds: the guest's own. The sentry checks the flags and the times, and the guest kernel
//! checks the clock.

use std::sync::Arc;

use super::read_timespec;
use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::file::{O_CLOEXEC, O_NONBLOCK, O_RDWR, install, lookup, real_file};
use crate::platform::{Errno, HostFd, SysResult};
use crate::signals::write_out;
use crate::sys::{CallTable, nr};

/// `TFD_CLOEXEC`, `TFD_NONBLOCK`.
pub const TFD_CLOEXEC: u32 = O_CLOEXEC;
pub const TFD_NONBLOCK: u32 = O_NONBLOCK;
/// `TFD_TIMER_ABSTIME`, `TFD_TIMER_CANCEL_ON_SET`.
pub const TFD_TIMER_ABSTIME: u32 = 1;
pub const TFD_TIMER_CANCEL_ON_SET: u32 = 2;

pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::TIMERFD_CREATE, timerfd_create);
    table.handle(nr::TIMERFD_SETTIME, timerfd_settime);
    table.handle(nr::TIMERFD_GETTIME, timerfd_gettime);
}

/// `timerfd_create(clock, flags)`: the file opens read-write.
fn timerfd_create(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (clock, flags) = (ctx.arg_u32(0), ctx.arg_u32(1));
    if flags & !(TFD_CLOEXEC | TFD_NONBLOCK) != 0 {
        return Err(Errno::EINVAL);
    }
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.timerfd_create(clock)?;
    let file = real_file(
        HostFd::new(raw, host),
        FileKind::TimerFd,
        O_RDWR | (flags & TFD_NONBLOCK),
    );
    let n = install(ctx, &file, flags & TFD_CLOEXEC != 0)?;
    Ok(n as u32 as u64)
}

/// The real descriptor of a timerfd: `O_PATH` `EBADF`, another file `EINVAL`.
fn timerfd_of(ctx: &mut ThreadContext, fd: i32) -> SysResult<i32> {
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if file.kind != FileKind::TimerFd {
        return Err(Errno::EINVAL);
    }
    file.raw().ok_or(Errno::EINVAL)
}

fn spec_bytes(w: [i64; 4]) -> [u8; 32] {
    let mut b = [0u8; 32];
    for (i, v) in w.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_ne_bytes());
    }
    b
}

/// `timerfd_settime(fd, flags, new, old)`: the time is read and checked before the descriptor.
fn timerfd_settime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, flags, new, old) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg(2), ctx.arg(3));
    let interval = read_timespec(ctx, new)?;
    let value = read_timespec(ctx, new + 16)?;
    if flags & !(TFD_TIMER_ABSTIME | TFD_TIMER_CANCEL_ON_SET) != 0 {
        return Err(Errno::EINVAL);
    }
    let raw = timerfd_of(ctx, fd)?;
    let before =
        ctx.host()
            .timerfd_settime(raw, flags, [interval.0, interval.1, value.0, value.1])?;
    if old != 0 {
        write_out(ctx, old, &spec_bytes(before))?;
    }
    Ok(0)
}

/// `timerfd_gettime(fd, cur)`.
fn timerfd_gettime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, cur) = (ctx.arg_i32(0), ctx.arg(1));
    let raw = timerfd_of(ctx, fd)?;
    let setting = ctx.host().timerfd_gettime(raw)?;
    write_out(ctx, cur, &spec_bytes(setting))?;
    Ok(0)
}
