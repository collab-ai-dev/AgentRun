//! What a tenant reads of the system as a whole (`sysinfo`, `syslog`, `getrandom`) and the calls
//! that act on the guest as a whole, which every caller is refused.

use crate::context::ThreadContext;
use crate::io::user;
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_ADMIN;

/// `syslog` actions.
pub const SYSLOG_ACTION_READ_ALL: i32 = 3;
pub const SYSLOG_ACTION_SIZE_BUFFER: i32 = 10;
/// The log buffer `syslog` names.
pub const SYSLOG_BUFFER: u64 = 131_072;

/// `getrandom` flags.
pub const GRND_NONBLOCK: u32 = 1;
pub const GRND_RANDOM: u32 = 2;
pub const GRND_INSECURE: u32 = 4;
/// One `getrandom` answers at most this many bytes.
pub const GETRANDOM_MAX: usize = 1 << 20;
/// The bytes a `getrandom` takes on the stack.
const GETRANDOM_STACK: usize = 256;

/// The offset of the 16-bit `procs` field of the `sysinfo` record.
const SYSINFO_PROCS: usize = 80;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::SYSINFO, sysinfo);
    table.handle(nr::SYSLOG, syslog);
    table.handle(nr::GETRANDOM, getrandom);
    // Calls that act on the guest as a whole or past the view: every caller is refused before
    // any check of its arguments, and no refusal is counted.
    for n in [
        nr::VHANGUP,
        nr::ACCT,
        nr::SWAPON,
        nr::SWAPOFF,
        nr::REBOOT,
        nr::IOPL,
        nr::IOPERM,
        nr::INIT_MODULE,
        nr::DELETE_MODULE,
        nr::QUOTACTL,
        nr::KEXEC_LOAD,
        nr::FINIT_MODULE,
        nr::KEXEC_FILE_LOAD,
    ] {
        table.refuse(n, Errno::EPERM);
    }
    for n in [
        nr::IO_URING_SETUP,
        nr::IO_URING_ENTER,
        nr::IO_URING_REGISTER,
    ] {
        table.refuse(n, Errno::ENOSYS);
    }
}

/// `sysinfo`: the guest's record, its `procs` the count of processes in the sentry's table
/// (every PID namespace, zombies until their reap), written at once.
pub fn sysinfo(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let mut rec = [0u8; 112];
    ctx.kernel.host().sysinfo(&mut rec)?;
    let procs = ctx.kernel.table.lock().process_count();
    let procs = u16::try_from(procs).unwrap_or(u16::MAX);
    rec[SYSINFO_PROCS..SYSINFO_PROCS + 2].copy_from_slice(&procs.to_le_bytes());
    user::write(ctx, addr, &rec)?;
    Ok(0)
}

/// `syslog`: a read of the whole log answers 0 bytes (a null buffer or a negative length
/// `EINVAL`), the buffer size 131,072; every other known action `EPERM`; an unknown action
/// `EINVAL` for a caller with `CAP_SYS_ADMIN`, else `EPERM`.
pub fn syslog(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (action, buf, len) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_i32(2));
    match action {
        SYSLOG_ACTION_READ_ALL => {
            if buf == 0 || len < 0 {
                return Err(Errno::EINVAL);
            }
            Ok(0)
        }
        SYSLOG_ACTION_SIZE_BUFFER => Ok(SYSLOG_BUFFER),
        0..=10 => Err(Errno::EPERM),
        _ if ctx.creds().has(CAP_SYS_ADMIN) => Err(Errno::EINVAL),
        _ => Err(Errno::EPERM),
    }
}

/// `getrandom(buf, count, flags)`: a flag outside the three, or `GRND_RANDOM` with
/// `GRND_INSECURE`, `EINVAL`; the count cut to 1 MiB; 0 answers 0. The guest's `getrandom`
/// fills a buffer of the sentry's (on the stack up to 256 bytes) and the bytes land at the
/// thread's return, or at once when they pass its room.
pub fn getrandom(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, count, flags) = (ctx.arg(0), ctx.arg(1), ctx.arg_u32(2));
    if flags & !(GRND_NONBLOCK | GRND_RANDOM | GRND_INSECURE) != 0
        || flags & (GRND_RANDOM | GRND_INSECURE) == GRND_RANDOM | GRND_INSECURE
    {
        return Err(Errno::EINVAL);
    }
    let count = usize::try_from(count)
        .unwrap_or(GETRANDOM_MAX)
        .min(GETRANDOM_MAX);
    if count == 0 {
        return Ok(0);
    }
    if crate::io::carry::getrandom(ctx, addr, count as u64, flags) {
        return Ok(0);
    }
    let host = ctx.kernel.host();
    let mut stack = [0u8; GETRANDOM_STACK];
    let mut heap;
    let buf: &mut [u8] = if count <= GETRANDOM_STACK {
        &mut stack[..count]
    } else {
        heap = vec![0u8; count];
        &mut heap
    };
    let n = host.getrandom(buf, flags)?;
    user::land(ctx, addr, &buf[..n])?;
    Ok(n as u64)
}

#[cfg(test)]
#[path = "info.test.rs"]
mod tests;
