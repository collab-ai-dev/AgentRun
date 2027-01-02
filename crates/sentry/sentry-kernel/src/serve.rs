//! Serving a system call, in a fixed order: record the call, settle the identity, the trace and
//! the filter, dispatch, then finish (I/O accounting, the subsystems' look after a call, the
//! result in `rax`, the restart code, the syscall-exit stop).

use crate::account::{SWITCH_CALLS, SWITCH_LATENCY};
use crate::context::{ThreadContext, Worn};
use crate::platform::{Errno, SysResult};
use crate::signals::SIGKILL;
use crate::sys::dispatch;
use crate::task::ExitStatus;
use crate::task::thread::{WORK_SECCOMP_MASK, WORK_SYSCALL_STOPS, WORK_TRACE_MASK, WORK_TRACED};
use crate::{io, proc, ptrace};

/// Serves call `nr`, the number of a system call exit.
pub fn serve(ctx: &mut ThreadContext, nr: u64) {
    // 1. The call number and the original `rax`; the number stays in `rax` for a restart until
    //    the result lands.
    ctx.call.nr = nr;
    ctx.call.orig_rax = nr;
    ctx.regs.rax = nr;
    ctx.result.rax_final = false;
    ctx.carry.serve_yourself = false;
    ctx.carry.standing_error = None;
    ctx.carry.standing_count = None;
    // 2. The metrics, while a call metric is on: the number counted before the trace and the
    //    filter, so a call either decides is counted too, and the rest of the steps timed.
    #[cfg(any(test, feature = "trace-calls", feature = "report-refusals"))]
    crate::callrecord::started(ctx);
    if ctx.switches != 0 {
        serve_counted(ctx, nr);
    } else {
        serve_steps(ctx);
    }
    #[cfg(any(test, feature = "trace-calls", feature = "report-refusals"))]
    if !ctx.carry.armed {
        crate::callrecord::ended(ctx, ctx.regs.rax);
    }
}

/// A call served while a call metric is on: counted, and timed where asked.
#[cold]
#[inline(never)]
fn serve_counted(ctx: &mut ThreadContext, nr: u64) {
    let switches = ctx.switches;
    let metrics = ctx.metrics.get_or_insert_with(Box::default);
    if switches & SWITCH_CALLS != 0 {
        metrics.count(nr);
    }
    let start = (switches & SWITCH_LATENCY != 0).then(|| ctx.kernel.host().cycles());
    serve_steps(ctx);
    if let Some(start) = start {
        let cycles = ctx.kernel.host().cycles().wrapping_sub(start);
        if let Some(m) = ctx.metrics.as_mut() {
            m.time(cycles);
        }
    }
}

/// The steps of a call after its metrics: the identity, the trace and the filter, the dispatch,
/// then the finish.
#[inline(always)]
fn serve_steps(ctx: &mut ThreadContext) {
    // The identity.
    if !settle_identity(ctx) {
        return;
    }
    // The trace and the filter, each of which may finish the call.
    let work = ctx.thread.work();
    if work != 0 {
        if work & WORK_TRACE_MASK != 0 {
            ctx.space.drop_copied();
            if ptrace::syscall_entry(ctx) {
                return;
            }
        }
        if work & WORK_SECCOMP_MASK != 0 && proc::seccomp(ctx) {
            return;
        }
    }
    let nr = ctx.call.nr;
    // The dispatch.
    ctx.file_kinds = io::file_kinds(ctx, nr);
    let result = dispatch(ctx, nr);
    // A carried call: the next enter runs it.
    if ctx.carry.armed {
        return;
    }
    // The finish.
    finish(ctx, nr, result, work & WORK_TRACED != 0);
}

/// A redo: serves the call again with "serve it yourself" set, then finishes it with the work
/// word read after the dispatch. A redo dispatch is not counted in the call metrics.
pub fn redo(ctx: &mut ThreadContext) {
    ctx.carry.armed = false;
    ctx.carry.serve_yourself = true;
    ctx.result.rax_final = false;
    let nr = ctx.call.nr;
    ctx.regs.rax = nr;
    let result = dispatch(ctx, nr);
    if ctx.carry.armed {
        return;
    }
    let traced = ctx.thread.work() & WORK_TRACED != 0;
    finish(ctx, nr, result, traced);
    #[cfg(any(test, feature = "trace-calls", feature = "report-refusals"))]
    crate::callrecord::ended(ctx, ctx.regs.rax);
}

/// Wears the thread's file identity when its credentials changed since the last wear: one compare
/// of the generation. A failure ends the process by `SIGKILL`: no call runs with an identity the
/// process does not hold. Answers whether the call goes on.
pub fn settle_identity(ctx: &mut ThreadContext) -> bool {
    let generation = ctx.thread.creds.generation();
    if ctx.worn == (Worn::Tenant { generation }) {
        if !matches!(&ctx.creds_kept, Some((g, _)) if *g == generation) {
            ctx.keep_creds();
        }
        return true;
    }
    match wear_identity(ctx) {
        Ok(()) => true,
        Err(_) => {
            let killed = ExitStatus::Signaled {
                signo: SIGKILL,
                core: false,
            };
            proc::kill_process(&ctx.kernel, &ctx.process, killed);
            false
        }
    }
}

/// Wears the thread's current file identity, and keeps its credentials between calls.
pub fn wear_identity(ctx: &mut ThreadContext) -> SysResult<()> {
    let generation = ctx.thread.creds.generation();
    let creds = ctx.thread.creds.get();
    let identity = creds.file_identity();
    match ctx.kernel.host().wear(Some(&identity)) {
        Ok(()) => {
            ctx.worn = Worn::Tenant { generation };
            ctx.creds_kept = Some((generation, creds));
            Ok(())
        }
        Err(e) => {
            ctx.worn = Worn::Unknown;
            Err(e)
        }
    }
}

/// The finish of a call that the handler served.
fn finish(ctx: &mut ThreadContext, nr: u64, result: SysResult<u64>, traced_at_entry: bool) {
    ctx.thread.io_counts.account(nr, &result);
    io::after_call(ctx, nr, &result);
    if !ctx.result.rax_final {
        ctx.regs.rax = match result {
            Ok(v) => v,
            Err(e) => e.to_rax(),
        };
    }
    ctx.result.restart = match result {
        Err(e) if e.is_restart() => e.0 as u16,
        _ => 0,
    };
    if traced_at_entry && ctx.thread.work() & WORK_SYSCALL_STOPS != 0 && !ctx.result.ends {
        ptrace::syscall_exit(ctx);
    }
}

/// The answer of a carried call that the last enter ran and that passed: its I/O is accounted at
/// this exit.
///
/// A kick before the enter leaves the call armed: the switcher ran nothing, so the call stays
/// armed until an exit that answers it.
pub fn carried_done(ctx: &mut ThreadContext) {
    if let Some(result) = ctx.space.call_done() {
        ctx.carry.armed = false;
        let nr = ctx.call.nr;
        ctx.thread.io_counts.account(nr, &result);
        #[cfg(any(test, feature = "trace-calls", feature = "report-refusals"))]
        crate::callrecord::ended(ctx, result.unwrap_or_else(Errno::to_rax));
    }
}

/// The errno a failed carried call stands for, as a redo's first request answers it.
pub fn standing_error(ctx: &ThreadContext) -> Option<Errno> {
    ctx.carry.standing_error
}

#[cfg(test)]
#[path = "serve.test.rs"]
mod tests;
