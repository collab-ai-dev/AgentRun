//! The mask and wait calls: `rt_sigprocmask`, `rt_sigpending`, `rt_sigtimedwait`,
//! `rt_sigsuspend`, `pause`, and `restart_syscall`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::info::MARK_TIMER;
use super::{UNBLOCKABLE, read_bytes, read_u64, takeable, write_out};
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::time;
use crate::wait::{Deadline, WaitEnd, Watch};

const SIG_BLOCK: u32 = 0;
const SIG_UNBLOCK: u32 = 1;
const SIG_SETMASK: u32 = 2;

/// `rt_sigprocmask(how, set, oldset, size)`.
pub(crate) fn rt_sigprocmask(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (how, set, oldset) = (ctx.arg_u32(0), ctx.arg(1), ctx.arg(2));
    if ctx.arg(3) != 8 {
        return Err(Errno::EINVAL);
    }
    let blocked = &ctx.thread.signals.blocked;
    let old = blocked.load(Ordering::SeqCst);
    if set != 0 {
        let new = read_u64(ctx, set)? & !UNBLOCKABLE;
        let mask = match how {
            SIG_BLOCK => old | new,
            SIG_UNBLOCK => old & !new,
            SIG_SETMASK => new,
            _ => return Err(Errno::EINVAL),
        };
        ctx.thread.signals.blocked.store(mask, Ordering::SeqCst);
    }
    if oldset != 0 {
        write_out(ctx, oldset, &old.to_ne_bytes())?;
    }
    Ok(0)
}

/// `rt_sigpending(set, size)`.
pub(crate) fn rt_sigpending(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (set, size) = (ctx.arg(0), ctx.arg(1));
    if size > 8 {
        return Err(Errno::EINVAL);
    }
    let pending = (ctx.thread.signals.pending.set() | ctx.process.signals.pending.set())
        & ctx.thread.signals.blocked.load(Ordering::SeqCst);
    write_out(ctx, set, &pending.to_ne_bytes()[..size as usize])?;
    Ok(0)
}

/// A timespec read from the application: a negative second or a nanosecond outside 0 to
/// 999,999,999 answers `EINVAL`.
pub(crate) fn read_timespec(ctx: &ThreadContext, addr: u64) -> SysResult<(i64, i64)> {
    let mut b = [0u8; 16];
    read_bytes(ctx, addr, &mut b)?;
    let mut s = [0u8; 8];
    s.copy_from_slice(&b[0..8]);
    let mut n = [0u8; 8];
    n.copy_from_slice(&b[8..16]);
    let (sec, nsec) = (i64::from_ne_bytes(s), i64::from_ne_bytes(n));
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(Errno::EINVAL);
    }
    Ok((sec, nsec))
}

/// An itimerspec read from the application in one read of its 32 bytes (the switcher's copy of
/// the arguments serves it): the interval, then the value, each checked as a timespec.
pub(crate) fn read_itimerspec(
    ctx: &ThreadContext,
    addr: u64,
) -> SysResult<((i64, i64), (i64, i64))> {
    let mut b = [0u8; 32];
    read_bytes(ctx, addr, &mut b)?;
    let word = |at: usize| {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[at..at + 8]);
        i64::from_ne_bytes(w)
    };
    let check = |sec: i64, nsec: i64| {
        if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
            Err(Errno::EINVAL)
        } else {
            Ok((sec, nsec))
        }
    };
    let interval = check(word(0), word(8))?;
    let value = check(word(16), word(24))?;
    Ok((interval, value))
}

/// Nanoseconds of a valid timespec, saturating.
pub(crate) fn ns_of(t: (i64, i64)) -> u64 {
    (t.0 as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(t.1 as u64)
}

/// `rt_sigtimedwait(set, info, timeout, size)`.
pub(crate) fn rt_sigtimedwait(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (set, uinfo, timeout) = (ctx.arg(0), ctx.arg(1), ctx.arg(2));
    if ctx.arg(3) != 8 {
        return Err(Errno::EINVAL);
    }
    let set = read_u64(ctx, set)? & !UNBLOCKABLE;
    let timeout = if timeout != 0 {
        Some(ns_of(read_timespec(ctx, timeout)?))
    } else {
        None
    };
    let thread = Arc::clone(&ctx.thread);
    let process = Arc::clone(&ctx.process);
    let host = Arc::clone(ctx.kernel.host());
    thread.signals.waitmask.store(set, Ordering::SeqCst);
    let take = || {
        thread
            .signals
            .pending
            .take(!set)
            .or_else(|| process.signals.pending.take(!set))
    };
    let taken = match timeout {
        Some(0) => take().ok_or(WaitEnd::Timeout),
        _ => {
            let deadline = timeout.map(|t| Deadline {
                at_ns: ctx.kernel.now_ns().saturating_add(t),
                slack: true,
            });
            thread.block_until(&host, deadline, Watch::Park, |_| take())
        }
    };
    thread.signals.waitmask.store(0, Ordering::SeqCst);
    let mut info = match taken {
        Ok(info) => info,
        Err(WaitEnd::Timeout) => return Err(Errno::EAGAIN),
        Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTNOHAND),
        Err(WaitEnd::Error(e)) => return Err(e),
    };
    if info.has(MARK_TIMER) {
        time::timer_taken(ctx, &mut info);
    }
    if uinfo != 0 {
        write_out(ctx, uinfo, &info.to_bytes())?;
    }
    Ok(u64::from(info.signo))
}

/// Waits until a signal the thread's mask lets through is pending, or an interrupt.
fn wait_for_signal(ctx: &ThreadContext) {
    let thread = Arc::clone(&ctx.thread);
    let process = Arc::clone(&ctx.process);
    let host = Arc::clone(ctx.kernel.host());
    let _ = thread.block_until(&host, None, Watch::Park, |_| {
        takeable(&thread, &process).then_some(())
    });
}

/// `rt_sigsuspend(set, size)`.
pub(crate) fn rt_sigsuspend(ctx: &mut ThreadContext) -> SysResult<u64> {
    let set = ctx.arg(0);
    if ctx.arg(1) != 8 {
        return Err(Errno::EINVAL);
    }
    let mask = read_u64(ctx, set)?;
    super::set_saved_mask(ctx, mask);
    wait_for_signal(ctx);
    Err(Errno::ERESTARTNOHAND)
}

/// `pause()`.
pub(crate) fn pause(ctx: &mut ThreadContext) -> SysResult<u64> {
    wait_for_signal(ctx);
    Err(Errno::ERESTARTNOHAND)
}

/// `restart_syscall()`: resumes the block's sleep, poll or futex wait; `EINTR` with no block.
pub(crate) fn restart_syscall(ctx: &mut ThreadContext) -> SysResult<u64> {
    match ctx.signals.restart.take() {
        Some(block) => (block.resume)(ctx, block.args),
        None => Err(Errno::EINTR),
    }
}
