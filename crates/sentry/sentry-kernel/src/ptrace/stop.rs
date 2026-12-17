//! The tracee's side: stops, the syscall stops, signal-delivery, group, interrupt and event
//! stops, the exit event, a child's trace, and the tracer's side of its end and its wait.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{
    PTRACE_EVENT_EXEC, PTRACE_EVENT_EXIT, PTRACE_EVENT_STOP, PTRACE_O_EXITKILL,
    PTRACE_O_TRACECLONE, PTRACE_O_TRACEEXEC, PTRACE_O_TRACEEXIT, PTRACE_O_TRACEFORK,
    PTRACE_O_TRACESYSGOOD, PTRACE_O_TRACEVFORK, Resume, StopKind, StopState, Trace,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::Errno;
use crate::signals::{
    CLD_TRAPPED, MARK_TRACED, SA_NOCLDSTOP, SI_KERNEL, SI_USER, SIG_IGN, SIGCHLD, SIGKILL, SIGSTOP,
    SIGTRAP, SigInfo, action_of, pending_for, send_process, send_thread, settle_fpu,
};
use crate::task::thread::{
    WORK_PTRACE_INTERRUPT, WORK_SYSCALL_STOPS, WORK_SYSEMU, WORK_TRACE_MASK, WORK_TRACED,
};
use crate::task::{Process, Thread};
use crate::wait::{WaitEnd, Watch};

/// What a stop ended with.
#[derive(Debug, Default)]
struct Outcome {
    resume: Option<Resume>,
    /// The stop's siginfo as the tracer left it.
    info: Option<SigInfo>,
    /// The trace ended (a detach, or the tracer's end) or the tracee was killed.
    gone: bool,
}

/// Sets bits of the work word, keeping the filter's flags.
pub(crate) fn set_work_bits(thread: &Thread, set: u32, clear: u32) {
    let (a, f, w) = thread.filter_allows();
    let work = (thread.work() & !clear) | set;
    thread.set_work(work, a, f, w);
}

/// The trap info of a stop: `SIGTRAP` with the stop's code, the tracee's ID and its uid.
fn trap_info(ctx: &ThreadContext, code: i32) -> SigInfo {
    let tid = ctx.process.pidns().local_id(ctx.thread.id()).unwrap_or(0);
    SigInfo::sent(SIGTRAP, code, tid, ctx.creds().ruid)
}

/// Tells the tracer of a stop: `SIGCHLD` with `CLD_TRAPPED` unless its process ignores
/// `SIGCHLD` or set `SA_NOCLDSTOP`; then wakes its waiters.
fn tell_tracer(ctx: &ThreadContext, trace: &Trace, code: i32) {
    let Some(tp) = trace.tracer_process.upgrade() else {
        return;
    };
    let a = action_of(&tp, SIGCHLD);
    if a.handler != SIG_IGN && a.flags & SA_NOCLDSTOP == 0 {
        let pid = tp.pidns().local_id(ctx.thread.id()).unwrap_or(0);
        let info = SigInfo::child(SIGCHLD, CLD_TRAPPED, pid, ctx.creds().ruid, code & 0x7f);
        let _ = send_process(&ctx.kernel, &tp, info, false);
    }
    tp.signals.waiters.wake(&**ctx.kernel.host());
}

/// Whether an interrupt ends a stop: a pending `SIGKILL`, the process's end, or an exec of
/// another thread.
fn stop_broken(ctx: &ThreadContext) -> bool {
    if pending_for(&ctx.thread, &ctx.process, SIGKILL) {
        return true;
    }
    let s = ctx.process.state.lock();
    s.exiting.is_some() || (s.exec_tid != 0 && s.exec_tid != ctx.thread.id())
}

/// A stop: the FPU state copied (a pending FPU part settled first), the stop installed, the
/// tracer told; then a wait until the trace ends or a resume comes; then the tracer's changes.
fn stop(ctx: &mut ThreadContext, kind: StopKind, code: i32, info: Option<SigInfo>) -> Outcome {
    let Some(trace) = ctx.thread.ptrace.get() else {
        return Outcome {
            gone: true,
            ..Outcome::default()
        };
    };
    if !settle_fpu(ctx) {
        return Outcome {
            gone: true,
            ..Outcome::default()
        };
    }
    let host = Arc::clone(ctx.kernel.host());
    let fpu = host
        .fpu_size()
        .ok()
        .and_then(|n| {
            let mut b = vec![0u8; n];
            host.fpu_get(&mut b).ok().map(|()| b)
        })
        .unwrap_or_default();
    {
        let mut st = trace.state.lock();
        if st.ended {
            return Outcome {
                gone: true,
                ..Outcome::default()
            };
        }
        st.stop = Some(StopState {
            kind,
            code,
            info,
            regs: ctx.regs,
            orig_rax: ctx.call.orig_rax,
            fpu,
            regs_changed: false,
            fpu_changed: false,
            reported: false,
        });
        st.resume = None;
    }
    tell_tracer(ctx, &trace, code);
    let thread = Arc::clone(&ctx.thread);
    let broken = loop {
        let r = thread.block_until(&host, None, Watch::Park, |_| {
            let st = trace.state.lock();
            (st.ended || st.resume.is_some()).then_some(())
        });
        match r {
            Ok(()) => break false,
            Err(WaitEnd::Interrupted) => {
                if stop_broken(ctx) {
                    break true;
                }
                thread.take_interrupt();
            }
            Err(_) => {}
        }
    };
    let (stopped, resume, ended) = {
        let mut st = trace.state.lock();
        (st.stop.take(), st.resume.take(), st.ended)
    };
    let mut out = Outcome {
        resume,
        info: None,
        gone: ended || broken,
    };
    if let Some(s) = stopped {
        if s.regs_changed {
            ctx.regs = s.regs;
            ctx.call.orig_rax = s.orig_rax;
        }
        if s.fpu_changed && host.fpu_set(Some(&s.fpu)).is_err() {
            out.gone = true;
        }
        out.info = s.info;
    }
    if broken {
        out.resume = None;
    }
    out
}

/// The signal a resume asks the tracee to take.
fn resume_signal(out: &Outcome) -> u32 {
    match out.resume {
        Some(Resume::Run { signo }) | Some(Resume::Detach { signo }) => signo,
        _ => 0,
    }
}

/// Sends the signal a resume of a syscall or event stop names to the thread.
fn send_resume_signal(ctx: &ThreadContext, out: &Outcome) {
    let signo = resume_signal(out);
    if signo != 0 {
        let info = SigInfo::sent(signo, SI_USER, 0, 0);
        let _ = send_thread(&ctx.kernel, &ctx.process, &ctx.thread, info, false);
    }
}

fn syscall_code(trace: &Trace) -> i32 {
    if trace.options() & PTRACE_O_TRACESYSGOOD != 0 {
        SIGTRAP as i32 | 0x80
    } else {
        SIGTRAP as i32
    }
}

/// The syscall-entry stop of a traced thread. Answers whether the tracer took the call away (its
/// `rax` is then final).
pub fn syscall_entry(ctx: &mut ThreadContext) -> bool {
    let work = ctx.thread.work();
    if work & (WORK_SYSCALL_STOPS | WORK_SYSEMU) == 0 {
        return false;
    }
    let Some(trace) = ctx.thread.ptrace.get() else {
        return false;
    };
    let code = syscall_code(&trace);
    ctx.regs.rax = Errno::ENOSYS.to_rax();
    let info = trap_info(ctx, code);
    let out = stop(ctx, StopKind::SyscallEntry, code, Some(info));
    if pending_for(&ctx.thread, &ctx.process, SIGKILL) {
        ctx.result.rax_final = true;
        return true;
    }
    send_resume_signal(ctx, &out);
    // `SYSEMU` as it was when the call stopped decides the skip, whatever the resume asks now.
    if work & WORK_SYSEMU != 0 {
        ctx.result.rax_final = true;
        return true;
    }
    if ctx.call.orig_rax == u64::MAX {
        ctx.result.rax_final = true;
        if ctx.thread.work() & WORK_SYSCALL_STOPS != 0 {
            syscall_exit(ctx);
        }
        return true;
    }
    ctx.call.nr = ctx.call.orig_rax;
    false
}

/// The syscall-exit stop of a thread traced at entry that asks syscall stops. A tracer that
/// changed the registers inside a call sets the restart code again from `-rax`.
pub fn syscall_exit(ctx: &mut ThreadContext) {
    let Some(trace) = ctx.thread.ptrace.get() else {
        return;
    };
    let code = syscall_code(&trace);
    let info = trap_info(ctx, code);
    let before = ctx.regs;
    let out = stop(ctx, StopKind::SyscallExit, code, Some(info));
    if ctx.regs != before && ctx.call.orig_rax != u64::MAX {
        let e = (ctx.regs.rax as i64).wrapping_neg();
        ctx.result.restart = if (512..=516).contains(&e) {
            e as u16
        } else {
            0
        };
    }
    send_resume_signal(ctx, &out);
}

/// The signal-delivery stop of a taken signal. Answers the signal to deliver (with the **traced**
/// mark), or `None` when the tracer took it away. A tracer that went delivers the original.
pub fn signal_stop(ctx: &mut ThreadContext, info: SigInfo) -> Option<SigInfo> {
    let out = stop(ctx, StopKind::Signal, info.signo as i32, Some(info));
    // A `SIGKILL` that ended the stop (`PTRACE_KILL`) is the end: the stopped signal goes.
    if pending_for(&ctx.thread, &ctx.process, SIGKILL) {
        return None;
    }
    // A detach with a signal delivers that signal; a trace that ended with no resume delivers
    // the original.
    if out.resume.is_none() && (ctx.thread.work() & WORK_TRACED == 0 || out.gone) {
        let mut i = info;
        i.marks |= MARK_TRACED;
        return Some(i);
    }
    let signo = resume_signal(&out);
    if signo == 0 {
        return None;
    }
    let mut i = match out.info {
        Some(left) if left.signo == signo => left,
        _ => {
            let tracer = ctx.thread.ptrace.get().and_then(|t| t.tracer.upgrade());
            let pid = tracer
                .and_then(|t| t.process())
                .and_then(|p| ctx.process.pidns().local_id(p.id()))
                .unwrap_or(0);
            SigInfo::sent(signo, SI_USER, pid, 0)
        }
    };
    i.marks &= !crate::signals::MARK_TIMER;
    i.marks |= MARK_TRACED;
    Some(i)
}

/// The ptrace group stop of a traced thread, once for each continue sequence. Answers whether it
/// stopped.
pub fn group_stop(ctx: &mut ThreadContext, signo: u32, seq: u64) -> bool {
    let Some(trace) = ctx.thread.ptrace.get() else {
        return false;
    };
    {
        let mut st = trace.state.lock();
        if st.group_seq == Some(seq) {
            return false;
        }
        st.group_seq = Some(seq);
    }
    let (code, info) = if trace.seized {
        let code = signo as i32 | (PTRACE_EVENT_STOP as i32) << 8;
        (code, Some(trap_info(ctx, code)))
    } else {
        (signo as i32, None)
    };
    let out = stop(ctx, StopKind::Group, code, info);
    if out.resume == Some(Resume::Listen) {
        trace.state.lock().listening = true;
        crate::signals::wait_stopped(ctx);
        trace.state.lock().listening = false;
        // The end of a listen traps again (`EVENT_STOP`) before any signal is taken.
        if ctx.thread.work() & WORK_TRACED != 0 && !pending_for(&ctx.thread, &ctx.process, SIGKILL)
        {
            set_work_bits(&ctx.thread, WORK_PTRACE_INTERRUPT, 0);
        }
    }
    true
}

/// The stop of a ptrace interrupt: `EVENT_STOP`, or the stop's signal while the process is
/// stopped.
pub fn interrupt_stop(ctx: &mut ThreadContext) {
    set_work_bits(&ctx.thread, 0, WORK_PTRACE_INTERRUPT);
    let stopped = ctx.process.state.lock().signals.stop_signal();
    let low = stopped.unwrap_or(SIGTRAP) as i32;
    let code = low | (PTRACE_EVENT_STOP as i32) << 8;
    let info = trap_info(ctx, code);
    let out = stop(ctx, StopKind::Interrupt, code, Some(info));
    send_resume_signal(ctx, &out);
}

/// An event stop when the tracer set the event's option: `SIGTRAP | event << 8`, with the event
/// message. Answers whether the thread stopped.
pub fn event(ctx: &mut ThreadContext, ev: u32, msg: u64) -> bool {
    let Some(trace) = ctx.thread.ptrace.get() else {
        return false;
    };
    {
        let mut st = trace.state.lock();
        if st.options & (1 << ev) == 0 {
            return false;
        }
        st.event_msg = msg;
    }
    let code = SIGTRAP as i32 | (ev as i32) << 8;
    let info = trap_info(ctx, code);
    let out = stop(ctx, StopKind::Event(ev), code, Some(info));
    send_resume_signal(ctx, &out);
    true
}

/// An exec of a traced thread: the exec event with the old thread ID when the tracer asked it;
/// else a tracee that is not seized gets `SIGTRAP` (`SI_KERNEL`).
pub fn exec_traced(ctx: &mut ThreadContext, old_tid: i32) {
    let Some(trace) = ctx.thread.ptrace.get() else {
        return;
    };
    if trace.options() & PTRACE_O_TRACEEXEC != 0 {
        event(ctx, PTRACE_EVENT_EXEC, old_tid as u32 as u64);
    } else if !trace.seized {
        let _ = ctx
            .thread
            .signals
            .pending
            .push(SigInfo::kernel(SIGTRAP), u64::MAX, false);
    }
}

/// The trace of a new child of a traced creator: given when the clone's option is set or
/// `CLONE_PTRACE`, unless `CLONE_UNTRACED`. A seized child gets an interrupt, another a queued
/// `SIGSTOP`. Answers the event the creator stops at (0 for none).
pub fn clone_child(ctx: &ThreadContext, child: &Arc<Thread>, flags: u64, exit_signal: u32) -> u32 {
    const CLONE_VFORK: u64 = 0x4000;
    const CLONE_PTRACE: u64 = 0x2000;
    const CLONE_UNTRACED: u64 = 0x0080_0000;
    let Some(trace) = ctx.thread.ptrace.get() else {
        return 0;
    };
    let (ev, option) = if flags & CLONE_VFORK != 0 {
        (super::PTRACE_EVENT_VFORK, PTRACE_O_TRACEVFORK)
    } else if exit_signal == SIGCHLD {
        (super::PTRACE_EVENT_FORK, PTRACE_O_TRACEFORK)
    } else {
        (super::PTRACE_EVENT_CLONE, PTRACE_O_TRACECLONE)
    };
    let options = trace.options();
    let traced =
        (options & option != 0 || flags & CLONE_PTRACE != 0) && flags & CLONE_UNTRACED == 0;
    if traced
        && let (Some(tracer), Some(tp)) = (trace.tracer.upgrade(), trace.tracer_process.upgrade())
    {
        let linked = {
            let mut list = tp.ptrace.tracees.lock();
            let linked = !tracer.ptrace.released();
            if linked {
                let t = Trace::new(
                    &tracer,
                    &tp,
                    trace.seized,
                    options,
                    Arc::clone(&trace.creds),
                );
                *child.ptrace.trace.lock() = Some(t);
                list.push(Arc::clone(child));
            }
            linked
        };
        if linked {
            if trace.seized {
                set_work_bits(child, WORK_TRACED | WORK_PTRACE_INTERRUPT, 0);
            } else {
                set_work_bits(child, WORK_TRACED, 0);
                let _ = child
                    .signals
                    .pending
                    .push(SigInfo::kernel(SIGSTOP), u64::MAX, false);
            }
        }
    }
    if options & option != 0 { ev } else { 0 }
}

/// The ptrace exit event of a thread at its end, then the release of the traces it holds as a
/// tracer.
pub fn exit_event(ctx: &mut ThreadContext) {
    if ctx.thread.work() & WORK_TRACED != 0
        && let Some(trace) = ctx.thread.ptrace.get()
    {
        if trace.options() & PTRACE_O_TRACEEXIT != 0 {
            let status = ctx
                .process
                .state
                .lock()
                .exiting
                .map_or(0, |s| s.wait_status());
            event(ctx, PTRACE_EVENT_EXIT, status as u32 as u64);
        }
        let (status, replaced) = {
            let s = ctx.process.state.lock();
            let me = ctx.thread.id();
            (
                s.exiting.map_or(0, |s| s.wait_status()),
                me == ctx.process.id() && s.exec_tid != 0 && s.exec_tid != me,
            )
        };
        if replaced {
            // The first thread that another thread's exec replaces: its trace ends with no
            // report, and the exec takes its ID.
            if let Some(tp) = trace.tracer_process.upgrade() {
                tp.ptrace
                    .tracees
                    .lock()
                    .retain(|t| !Arc::ptr_eq(t, &ctx.thread));
            }
            trace.state.lock().ended = true;
            *ctx.thread.ptrace.trace.lock() = None;
            set_work_bits(&ctx.thread, 0, WORK_TRACE_MASK);
        } else {
            // The first thread of a process whose tracer is in another process than its parent:
            // the tracer hears of the end first, and the parent once the tracer reaped it. A
            // parent that traces its child hears as a parent: its zombie wait is the one report
            // of the end, so the trace keeps none.
            let mut as_tracee = true;
            if ctx.thread.id() == ctx.process.id()
                && let Some(tp) = trace.tracer_process.upgrade()
            {
                let mut s = ctx.process.state.lock();
                let parent = s.parent.upgrade();
                if parent.is_none_or(|p| !Arc::ptr_eq(&p, &tp)) {
                    s.held_for_tracer = true;
                } else {
                    as_tracee = false;
                }
            }
            if as_tracee {
                trace.state.lock().exit_status = Some(status);
            }
            if let Some(tp) = trace.tracer_process.upgrade() {
                tp.signals.waiters.wake(&**ctx.kernel.host());
            }
        }
    }
    release_tracer(&ctx.kernel, &ctx.thread, &ctx.process);
}

/// The tracer's end: under its process's tracee list the thread is marked "traces released" and
/// its tracees leave the list; each trace ends (a tracee in a reported signal-delivery stop with
/// no resume is detached with its signal dropped), `EXITKILL` sends `SIGKILL`, and the tracee
/// wakes.
pub fn release_tracer(kernel: &Kernel, tracer: &Arc<Thread>, process: &Arc<Process>) {
    let released = {
        let mut list = process.ptrace.tracees.lock();
        tracer.ptrace.released.store(true, Ordering::SeqCst);
        let mut mine = Vec::new();
        list.retain(|t| {
            let ours = t.ptrace.get().is_some_and(|tr| tr.traced_by(tracer));
            if ours {
                mine.push(Arc::clone(t));
            }
            !ours
        });
        mine
    };
    for t in released {
        let Some(trace) = t.ptrace.get() else {
            continue;
        };
        let kill = {
            let mut st = trace.state.lock();
            st.ended = true;
            let drop_signal = st
                .stop
                .as_ref()
                .is_some_and(|s| s.kind == StopKind::Signal && s.reported && st.resume.is_none());
            if drop_signal {
                st.resume = Some(Resume::Detach { signo: 0 });
            }
            st.options & PTRACE_O_EXITKILL != 0
        };
        *t.ptrace.trace.lock() = None;
        set_work_bits(&t, 0, WORK_TRACE_MASK);
        if kill && let Some(p) = t.process() {
            let _ = send_process(kernel, &p, SigInfo::kernel(SIGKILL), false);
        }
        // A first thread whose end waited for this tracer: its parent hears now.
        if let Some(p) = t.process()
            && p.id() == t.id()
        {
            crate::proc::exit::release_held(kernel, &p);
        }
        t.wake(&**kernel.host());
    }
}

/// What a tracer's wait found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceeReport {
    /// The tracee's ID in the waiter's namespace.
    pub tid: i32,
    /// The wait status.
    pub status: i32,
    /// `CLD_TRAPPED` for a stop, `CLD_EXITED` or `CLD_KILLED` for an end.
    pub code: i32,
}

/// `__WNOTHREAD`, `WNOWAIT`, `WEXITED`.
const WNOTHREAD: u32 = 0x2000_0000;
const WNOWAIT: u32 = 0x0100_0000;
const WEXITED: u32 = 4;

/// Whether a tracee is gone: its process ended and a wait reaped it.
fn tracee_gone(t: &Arc<Thread>) -> bool {
    t.process().is_none_or(|p| p.state.lock().reaped)
}

/// Drops the tracees a wait reaped from `process`'s list, so a wait neither counts them nor
/// reports them again; answers whether any tracee is left. The list is not held while a
/// tracee's state lock is taken.
pub fn forget_reaped(process: &Process) -> bool {
    let listed = process.ptrace.tracees.lock().clone();
    let gone: Vec<Arc<Thread>> = listed.into_iter().filter(tracee_gone).collect();
    let mut live = process.ptrace.tracees.lock();
    if !gone.is_empty() {
        live.retain(|t| !gone.iter().any(|g| Arc::ptr_eq(g, t)));
    }
    !live.is_empty()
}

/// A tracer's wait over its process's tracees: `__WNOTHREAD` keeps the calling thread's; a stop
/// is reported once (unless `WNOWAIT`); an ended tracee needs `WEXITED`, and the report of its
/// end unlinks it from the tracer. `pid` is a global ID to select one tracee, or `None` for any.
pub fn wait_tracees(ctx: &ThreadContext, pid: Option<i32>, options: u32) -> Option<TraceeReport> {
    let tracees = ctx.process.ptrace.tracees.lock().clone();
    for t in tracees {
        if pid.is_some_and(|p| p != t.id()) {
            continue;
        }
        if tracee_gone(&t) {
            continue;
        }
        let Some(trace) = t.ptrace.get() else {
            continue;
        };
        if options & WNOTHREAD != 0 && !trace.traced_by(&ctx.thread) {
            continue;
        }
        let tid = ctx.process.pidns().local_id(t.id()).unwrap_or(0);
        let mut st = trace.state.lock();
        let free = st.resume.is_none();
        if let Some(s) = st.stop.as_mut()
            && !s.reported
            && free
        {
            if options & WNOWAIT == 0 {
                s.reported = true;
            }
            return Some(TraceeReport {
                tid,
                status: 0x7f | s.code << 8,
                code: CLD_TRAPPED,
            });
        }
        if options & WEXITED != 0
            && let Some(status) = st.exit_status
        {
            let code = if status & 0x7f == 0 {
                crate::signals::CLD_EXITED
            } else {
                crate::signals::CLD_KILLED
            };
            if options & WNOWAIT == 0 {
                st.exit_status = None;
                st.ended = true;
                // The trace state is let go before the list is taken: a tracer's end takes the
                // list, then the trace state.
                drop(st);
                ctx.process
                    .ptrace
                    .tracees
                    .lock()
                    .retain(|x| !Arc::ptr_eq(x, &t));
                *t.ptrace.trace.lock() = None;
                set_work_bits(&t, 0, WORK_TRACE_MASK);
                // The tracer reaped the first thread's end: the parent hears of it now.
                if let Some(p) = t.process()
                    && p.id() == t.id()
                {
                    crate::proc::exit::release_held(&ctx.kernel, &p);
                }
            }
            return Some(TraceeReport { tid, status, code });
        }
    }
    None
}

/// The `SI_KERNEL` `SIGSTOP` of an attach.
pub(crate) fn attach_stop() -> SigInfo {
    SigInfo::sent(SIGSTOP, SI_KERNEL, 0, 0)
}
