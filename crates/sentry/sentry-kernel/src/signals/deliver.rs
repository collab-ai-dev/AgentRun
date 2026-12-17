//! Delivery before every enter: the fast path, the slow path's loop, stops, restarts, and the
//! force of a fault's signal.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::frame;
use super::info::{MARK_FORCED, MARK_FORCED_BLOCKED, MARK_TIMER, MARK_TRACED};
use super::{
    CLD_STOPPED, DefaultAction, SA_RESETHAND, SA_RESTART, SIG_DFL, SIG_IGN, SIGKILL, SIGSEGV,
    SIGSTOP, SigAction, SigInfo, Stop, UNBLOCKABLE, WaitReport, default_action, is_ns_init,
    notify_parent, takeable,
};
use crate::context::ThreadContext;
use crate::platform::{Errno, FrameFpu};
use crate::serve::redo;
use crate::sys::nr;
use crate::task::pending::bit;
use crate::task::thread::{WORK_PTRACE_INTERRUPT, WORK_TRACE_MASK};
use crate::task::{ExitStatus, ProcessState};
use crate::wait::Watch;
use crate::{proc, ptrace, time};

/// Delivers what is pending, before the thread's next enter.
pub fn deliver(ctx: &mut ThreadContext) {
    let traced = ctx.thread.work() & WORK_TRACE_MASK != 0;
    if !traced
        && ctx.signals.forced.is_none()
        && !ctx.process.attention()
        && !ctx.thread.stop_pending.load(Ordering::SeqCst)
        && !takeable(&ctx.thread, &ctx.process)
    {
        settle_no_handler(ctx);
        return;
    }
    slow(ctx);
}

/// No handler runs: the restart with no handler, and the saved mask back.
fn settle_no_handler(ctx: &mut ThreadContext) {
    apply_restart(ctx, None);
    if let Some(mask) = ctx.signals.saved_mask.take() {
        ctx.thread
            .signals
            .blocked
            .store(mask & !UNBLOCKABLE, Ordering::SeqCst);
    }
}

/// Applies the restart code of the last call, for a handler with `flags` or none: a restart moves
/// `rip` back 2 bytes and sets `rax` to the call served (`restart_syscall` for 516); otherwise `rax` is
/// `-EINTR`.
pub(crate) fn apply_restart(ctx: &mut ThreadContext, handler_flags: Option<u64>) {
    let code = std::mem::take(&mut ctx.result.restart);
    if code == 0 {
        return;
    }
    let restart = match (code, handler_flags) {
        (513, _) => true,
        (512 | 514 | 516, None) => true,
        (512, Some(flags)) => flags & SA_RESTART != 0,
        _ => false,
    };
    if restart {
        ctx.regs.rip = ctx.regs.rip.wrapping_sub(2);
        // The call served, a tracer's change of it included; a carried call that a kick
        // stopped before its enter keeps its number here though the kick cleared `orig_rax`.
        ctx.regs.rax = if code == 516 {
            u64::from(nr::RESTART_SYSCALL)
        } else {
            ctx.call.nr
        };
    } else {
        ctx.regs.rax = Errno::EINTR.to_rax();
    }
}

/// The group-exit of a fatal signal.
fn fatal(ctx: &mut ThreadContext, signo: u32) {
    let core = default_action(signo) == DefaultAction::Core;
    proc::exit_group(ctx, ExitStatus::Signaled { signo, core });
}

fn slow(ctx: &mut ThreadContext) {
    // 3. A carried call is served now, with the thread marked interrupted.
    if ctx.carry.armed {
        ctx.space.cancel_call();
        ctx.thread.interrupted.store(true, Ordering::SeqCst);
        redo(ctx);
    }
    // 4. The deferred writes.
    if ctx.space.flush_writes().is_err() {
        if matches!(ctx.space.take_fpu(), Some(FrameFpu::Save { .. })) {
            fatal(ctx, SIGSEGV);
            return;
        }
        ctx.regs.rax = Errno::EFAULT.to_rax();
    }
    ctx.space.drop_copied();
    // 5. The loop.
    loop {
        ctx.thread.take_interrupt();
        let me = ctx.thread.id();
        // The continue sequence is read before the take, with no lock. The state lock is taken
        // only when the process wants attention (an end, an exec, a stop) or this thread owes a
        // stop; else nothing it guards can hold the thread, and the read stands.
        let seq = ctx.process.signals.continue_seq.load(Ordering::SeqCst);
        let (end, told, seq, stopped) =
            if ctx.process.attention() || ctx.thread.stop_pending.load(Ordering::SeqCst) {
                let mut s = ctx.process.state.lock();
                if s.exiting.is_some() || (s.exec_tid != 0 && s.exec_tid != me) {
                    (true, None, 0, None)
                } else {
                    let mut told = None;
                    if ctx.thread.stop_pending.load(Ordering::SeqCst) {
                        ctx.thread.stop_pending.store(false, Ordering::SeqCst);
                        told = stop_check(&mut s);
                        ctx.process.update_attention(&s);
                    }
                    let stopped = s.signals.stop_signal();
                    let seq = ctx.process.signals.continue_seq.load(Ordering::SeqCst);
                    (false, told, seq, stopped)
                }
            } else {
                (false, None, seq, None)
            };
        if end {
            ctx.result.ends = true;
            return;
        }
        if let Some(signo) = told {
            notify_parent(&ctx.kernel, &ctx.process, CLD_STOPPED, signo as i32);
        }
        let work = ctx.thread.work();
        let traced = work & WORK_TRACE_MASK != 0;
        if traced {
            if let Some(signo) = stopped
                && ptrace::group_stop(ctx, signo, seq)
            {
                continue;
            }
            if work & WORK_PTRACE_INTERRUPT != 0 {
                ptrace::interrupt_stop(ctx);
                if ctx.result.ends {
                    return;
                }
                continue;
            }
        } else if stopped.is_some() {
            wait_stopped(ctx);
            continue;
        }
        // 5. Take a signal: one the thread forced on itself, then the thread's queue, then the
        // process's.
        let blocked = ctx.thread.signals.blocked.load(Ordering::SeqCst) & !UNBLOCKABLE;
        let taken = ctx.signals.forced.take().or_else(|| {
            ctx.thread
                .signals
                .pending
                .take(blocked)
                .or_else(|| ctx.process.signals.pending.take(blocked))
        });
        let Some(mut info) = taken else {
            settle_no_handler(ctx);
            return;
        };
        if info.has(MARK_TIMER) {
            time::timer_taken(ctx, &mut info);
        }
        // 6. The signal-delivery stop.
        if traced && info.signo != SIGKILL && !info.has(MARK_TRACED) {
            match ptrace::signal_stop(ctx, info) {
                Some(changed) => info = changed,
                None => {
                    if ctx.result.ends {
                        return;
                    }
                    continue;
                }
            }
            if ctx.result.ends {
                return;
            }
            // A signal the tracer named that the thread now blocks waits in the queue, within
            // the queue's limits as any send: a standard one already waiting absorbs it.
            let blocked = ctx.thread.signals.blocked.load(Ordering::SeqCst) & !UNBLOCKABLE;
            if blocked & bit(info.signo) != 0 && !info.has(MARK_FORCED) {
                info.marks |= MARK_TRACED;
                let limit = super::send::queue_limit(&ctx.process, &info);
                let _ = ctx.thread.signals.pending.push(info, limit, false);
                continue;
            }
        }
        // 7. The action, read once; `SA_RESETHAND` resets it in the same hold.
        let action = take_action(ctx, info.signo);
        let signo = info.signo;
        if info.has(MARK_FORCED) && (info.has(MARK_FORCED_BLOCKED) || !action.handles()) {
            fatal(ctx, signo);
            return;
        }
        // 8. Ignored and default actions.
        if action.handler == SIG_IGN {
            continue;
        }
        if action.handler == SIG_DFL {
            let act = default_action(signo);
            if matches!(act, DefaultAction::Ignore | DefaultAction::Continue) {
                continue;
            }
            if signo != SIGKILL && signo != SIGSTOP && is_ns_init(&ctx.process) {
                continue;
            }
            match act {
                DefaultAction::Stop => {
                    take_group_stop(ctx, signo, seq);
                    continue;
                }
                _ => {
                    fatal(ctx, signo);
                    return;
                }
            }
        }
        // 9. A handler: one frame a return.
        apply_restart(ctx, Some(action.flags));
        frame::build(ctx, &info, &action);
        return;
    }
}

/// Reads the action of `signo` once; a handler with `SA_RESETHAND` is reset to the default in
/// the same hold.
fn take_action(ctx: &ThreadContext, signo: u32) -> SigAction {
    let table = ctx.process.signals.actions.get();
    let mut t = table.lock();
    let a = t.get(signo);
    if a.handles() && a.flags & SA_RESETHAND != 0 {
        t.0[signo as usize] = SigAction::default();
    }
    a
}

/// After a thread counted itself (or ended): a stopping process whose threads all counted is
/// stopped. Answers the stop signal when the stop completed now, for the parent's report.
pub fn stop_check(state: &mut ProcessState) -> Option<u32> {
    let Stop::Stopping { signo } = state.signals.stop else {
        return None;
    };
    let waiting = state
        .threads
        .iter()
        .any(|t| t.alive() && t.stop_pending.load(Ordering::SeqCst));
    if waiting {
        return None;
    }
    state.signals.stop = Stop::Stopped { signo };
    state.signals.report = Some(WaitReport::Stopped(signo));
    Some(signo)
}

/// The take of a stop signal's default action: unless a continue came since the take, or the
/// process exits or execs, every other thread gets "stop pending" and the process is stopping
/// (stopped when there is no other thread).
fn take_group_stop(ctx: &mut ThreadContext, signo: u32, seq: u64) {
    let (others, told) = {
        let mut s = ctx.process.state.lock();
        if ctx.process.signals.continue_seq.load(Ordering::SeqCst) != seq
            || s.exiting.is_some()
            || s.exec_tid != 0
        {
            return;
        }
        let mut others = Vec::new();
        for t in &s.threads {
            if !Arc::ptr_eq(t, &ctx.thread) && t.alive() {
                t.stop_pending.store(true, Ordering::SeqCst);
                others.push(Arc::clone(t));
            }
        }
        s.signals.stop = Stop::Stopping { signo };
        let told = stop_check(&mut s);
        ctx.process.update_attention(&s);
        (others, told)
    };
    ctx.kernel
        .signals
        .any_stopped
        .store(true, Ordering::Relaxed);
    let host = Arc::clone(ctx.kernel.host());
    for t in &others {
        t.interrupt(&*host, ctx.kernel.log());
    }
    if let Some(signo) = told {
        notify_parent(&ctx.kernel, &ctx.process, CLD_STOPPED, signo as i32);
    }
}

/// A stopped thread that is not traced waits until the process continues or exits; a pending
/// `SIGKILL` ends the wait.
pub fn wait_stopped(ctx: &mut ThreadContext) {
    let host = Arc::clone(ctx.kernel.host());
    let thread = Arc::clone(&ctx.thread);
    let process = Arc::clone(&ctx.process);
    let _ = thread.block_until(&host, None, Watch::Park, |_| {
        if super::pending_for(&thread, &process, SIGKILL) {
            return Some(());
        }
        let s = process.state.lock();
        (!s.signals.stopped() || s.exiting.is_some()).then_some(())
    });
}

/// Forces a fault's signal on the thread: whether the thread blocked it is noted, it is
/// unblocked, and queued with its code, address, trap and error code. Its delivery ends the
/// process when it was blocked, ignored or default.
pub fn force_fault(
    ctx: &mut ThreadContext,
    signo: u32,
    code: i32,
    trap: u32,
    addr: u64,
    error: u64,
) {
    force_signal(ctx, SigInfo::fault(signo, code, trap, addr, error));
}

/// Forces `info` on the calling thread (a fault, a seccomp `RET_TRAP`). Only the thread itself
/// changes its mask, so a plain load and a store when the bit is set do; the first forced
/// signal waits in the context's slot (no queue lock), a second one in the thread's queue.
pub fn force_signal(ctx: &mut ThreadContext, mut info: SigInfo) {
    let b = bit(info.signo);
    let old = ctx.thread.signals.blocked.load(Ordering::SeqCst);
    if old & b != 0 {
        ctx.thread.signals.blocked.store(old & !b, Ordering::SeqCst);
        info.marks |= MARK_FORCED_BLOCKED;
    }
    info.marks |= MARK_FORCED;
    if ctx.signals.forced.is_none() {
        ctx.signals.forced = Some(info);
    } else {
        let _ = ctx.thread.signals.pending.push(info, u64::MAX, false);
    }
}
