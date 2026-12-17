//! Sending: the steps of a send, the permission, a namespace's init, job control at the send, the
//! kill calls, and the parent's report of a child's change.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::info::{SI_TKILL, SI_USER};
use super::{
    CLD_CONTINUED, CLD_STOPPED, SA_NOCLDSTOP, SIG_DFL, SIGCHLD, SIGCONT, SIGINFO_SIZE, SIGKILL,
    SIGSTOP, STOP_SIGNALS, SigInfo, Stop, WaitReport, action_of, read_bytes,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::task::cred::CAP_KILL;
use crate::task::pending::{SIGMAX, SIGRTMIN, bit};
use crate::task::rlimit::RLIMIT_SIGPENDING;
use crate::task::thread::WORK_TRACED;
use crate::task::{Credentials, PidNamespace, Process, Thread};

/// `PIDFD_SIGNAL_THREAD`, `PIDFD_SIGNAL_THREAD_GROUP`, `PIDFD_SIGNAL_PROCESS_GROUP`.
pub const PIDFD_SIGNAL_THREAD: u32 = 1;
pub const PIDFD_SIGNAL_THREAD_GROUP: u32 = 2;
pub const PIDFD_SIGNAL_PROCESS_GROUP: u32 = 4;

/// Whether the process is the init of a PID namespace that a tenant made.
pub fn is_ns_init(process: &Process) -> bool {
    let ns = process.pidns();
    !ns.is_first() && ns.local_id(process.id()) == Some(1)
}

/// Whether `sender` is a strict ancestor of `target`'s namespace.
pub fn sender_in_ancestor(sender: &Arc<PidNamespace>, target: &PidNamespace) -> bool {
    let mut at = target.parent();
    while let Some(ns) = at {
        if Arc::ptr_eq(ns, sender) {
            return true;
        }
        at = ns.parent();
    }
    false
}

fn traced(thread: &Thread) -> bool {
    thread.work() & WORK_TRACED != 0
}

fn blocks(thread: &Thread, signo: u32) -> bool {
    thread.signals.blocked.load(Ordering::SeqCst) & bit(signo) != 0
}

fn waits_for(thread: &Thread, signo: u32) -> bool {
    thread.signals.waitmask.load(Ordering::SeqCst) & bit(signo) != 0
}

/// The permission of the calling thread to send `signo` to a target of `target_creds` in
/// `target`.
pub fn may_signal(
    ctx: &ThreadContext,
    target: &Arc<Process>,
    target_creds: &Credentials,
    signo: u32,
) -> bool {
    if Arc::ptr_eq(target, &ctx.process) {
        return true;
    }
    if signo == SIGCONT {
        let mine = ctx.process.state.lock().sid;
        let theirs = target.state.lock().sid;
        if mine == theirs {
            return true;
        }
    }
    let c = ctx.creds();
    c.capable_over(&target_creds.userns, CAP_KILL)
        || c.euid == target_creds.suid
        || c.euid == target_creds.ruid
        || c.ruid == target_creds.suid
        || c.ruid == target_creds.ruid
}

/// The rule of a namespace's init: answers whether the call drops the signal (and answers 0).
fn init_drops(ctx: &ThreadContext, target: &Process, thread: Option<&Thread>, signo: u32) -> bool {
    if !is_ns_init(target) {
        return false;
    }
    if action_of(target, signo).handler != SIG_DFL {
        return false;
    }
    if (signo == SIGKILL || signo == SIGSTOP)
        && sender_in_ancestor(ctx.process.pidns(), target.pidns())
    {
        return false;
    }
    let first;
    let t = match thread {
        Some(t) => t,
        None => {
            first = target.threads().into_iter().next();
            match &first {
                Some(t) => t,
                None => return true,
            }
        }
    };
    !blocks(t, signo) && !traced(t)
}

/// Job control at the send. Answers the stop state's change the parent hears of.
fn job_control(kernel: &Kernel, process: &Arc<Process>, signo: u32) {
    if bit(signo) & STOP_SIGNALS != 0 {
        super::discard_everywhere(process, bit(SIGCONT));
        return;
    }
    if signo != SIGCONT && signo != SIGKILL {
        return;
    }
    if signo == SIGCONT {
        super::discard_everywhere(process, STOP_SIGNALS);
    }
    let (threads, told) = {
        let mut s = process.state.lock();
        // Raised under the state lock; a delivery reads it with no lock.
        process.signals.continue_seq.fetch_add(1, Ordering::SeqCst);
        let was = s.signals.stop;
        if !matches!(was, Stop::Stopping { .. } | Stop::Stopped { .. }) {
            return;
        }
        for t in &s.threads {
            t.stop_pending.store(false, Ordering::SeqCst);
        }
        let told = if signo == SIGKILL {
            s.signals.stop = Stop::Running;
            None
        } else {
            s.signals.stop = Stop::Continued;
            match was {
                Stop::Stopped { .. } => {
                    s.signals.report = Some(WaitReport::Continued);
                    Some((CLD_CONTINUED, SIGCONT as i32))
                }
                _ => Some((CLD_STOPPED, 0)),
            }
        };
        process.update_attention(&s);
        (s.threads.clone(), told)
    };
    let host = kernel.host();
    for t in &threads {
        t.wake(&**host);
    }
    match told {
        Some((code, status)) => notify_parent(kernel, process, code, status),
        None => wake_parent(kernel, process),
    }
}

fn wake_parent(kernel: &Kernel, process: &Process) {
    let parent = process.state.lock().parent.upgrade();
    if let Some(p) = parent {
        p.signals.waiters.wake(&**kernel.host());
    }
}

/// Tells the parent of a child's change: `SIGCHLD` with `code` and `status` (unless the parent
/// set `SA_NOCLDSTOP` and the change is a stop or a continue), then wakes the parent's waiters.
/// The sentry's process 1 hears nothing.
pub fn notify_parent(kernel: &Kernel, child: &Arc<Process>, code: i32, status: i32) {
    let parent = child.state.lock().parent.upgrade();
    let Some(parent) = parent else {
        return;
    };
    if Arc::ptr_eq(&parent, kernel.init()) {
        return;
    }
    let quiet = (code == CLD_STOPPED || code == CLD_CONTINUED)
        && action_of(&parent, SIGCHLD).flags & SA_NOCLDSTOP != 0;
    if !quiet {
        let pid = parent.pidns().local_id(child.id()).unwrap_or(0);
        // The child's real uid as the parent's user namespace reads it.
        let uid =
            crate::task::userns::uid_munged(&parent.credentials().userns, child.credentials().ruid);
        let info = SigInfo::child(SIGCHLD, code, pid, uid, status);
        let _ = send_process(kernel, &parent, info, false);
    }
    parent.signals.waiters.wake(&**kernel.host());
}

/// The queue limit of a real-time signal with a negative code: the target's soft
/// `RLIMIT_SIGPENDING`; unbounded otherwise.
pub(super) fn queue_limit(process: &Process, info: &SigInfo) -> u64 {
    if info.signo >= SIGRTMIN && info.code < 0 {
        process.state.lock().rlimits.get(RLIMIT_SIGPENDING).soft
    } else {
        u64::MAX
    }
}

/// Sends `info` to `process` (steps 3 to 6 of a send): job control, the drop of an ignored
/// signal, the queue, the interrupt of one thread. `timer` marks a timer's signal, which always
/// queues and does not check tracing. A refused real-time signal answers `EAGAIN`.
pub fn send_process(
    kernel: &Kernel,
    process: &Arc<Process>,
    info: SigInfo,
    timer: bool,
) -> SysResult<()> {
    queue_process(kernel, process, info, timer).map(|_| ())
}

/// [`send_process`], answering whether the signal was queued (false: dropped).
pub fn queue_process(
    kernel: &Kernel,
    process: &Arc<Process>,
    info: SigInfo,
    timer: bool,
) -> SysResult<bool> {
    let signo = info.signo;
    if signo == 0 || signo > SIGMAX {
        return Ok(false);
    }
    // A `SIGKILL` waits in the queue before job control wakes a stopped thread: the thread that
    // wakes finds it.
    if signo != SIGKILL {
        job_control(kernel, process, signo);
    }
    let threads = process.threads();
    if action_of(process, signo).ignores(signo)
        && !threads.iter().all(|t| blocks(t, signo))
        && (timer || !threads.iter().any(|t| traced(t)))
    {
        return Ok(false);
    }
    let limit = queue_limit(process, &info);
    process.signals.pending.push(info, limit, timer)?;
    let host = kernel.host();
    super::signalfd::notify(process, &**host, signo);
    if signo == SIGKILL {
        job_control(kernel, process, signo);
        for t in &threads {
            t.interrupt(&**host, kernel.log());
        }
        return Ok(true);
    }
    if let Some(t) = threads
        .iter()
        .find(|t| !blocks(t, signo) || waits_for(t, signo))
    {
        t.interrupt(&**host, kernel.log());
    }
    Ok(true)
}

/// Sends `info` to one thread of `process`. A `SIGKILL` counts as its process's.
pub fn send_thread(
    kernel: &Kernel,
    process: &Arc<Process>,
    thread: &Arc<Thread>,
    info: SigInfo,
    timer: bool,
) -> SysResult<()> {
    queue_thread(kernel, process, thread, info, timer).map(|_| ())
}

/// [`send_thread`], answering whether the signal was queued (false: dropped).
pub fn queue_thread(
    kernel: &Kernel,
    process: &Arc<Process>,
    thread: &Arc<Thread>,
    info: SigInfo,
    timer: bool,
) -> SysResult<bool> {
    let signo = info.signo;
    if signo == 0 || signo > SIGMAX {
        return Ok(false);
    }
    if signo != SIGKILL {
        job_control(kernel, process, signo);
    }
    if action_of(process, signo).ignores(signo)
        && !blocks(thread, signo)
        && (timer || !traced(thread))
    {
        return Ok(false);
    }
    let limit = queue_limit(process, &info);
    thread.signals.pending.push(info, limit, timer)?;
    let host = kernel.host();
    super::signalfd::notify(process, &**host, signo);
    if signo == SIGKILL {
        job_control(kernel, process, signo);
        for t in process.threads() {
            t.interrupt(&**host, kernel.log());
        }
        return Ok(true);
    }
    if !blocks(thread, signo) || waits_for(thread, signo) {
        thread.interrupt(&**host, kernel.log());
    }
    Ok(true)
}

/// The sender's info: its process ID in the target's namespace (0 when not visible there) and
/// its real uid as the target's user namespace reads it. A **queued** info keeps the IDs its
/// sender wrote, its uid read from the sender's user namespace into the target's.
fn translated(ctx: &ThreadContext, target: &Process, mut info: SigInfo) -> SigInfo {
    use crate::task::userns::{same, to_kernel_uid, uid_munged};
    let mine = ctx.creds();
    let theirs = target.credentials();
    if !info.has(super::MARK_QUEUED) {
        info.pid = target.pidns().local_id(ctx.process.id()).unwrap_or(0);
        info.uid = uid_munged(&theirs.userns, mine.ruid);
    } else if !same(&mine.userns, &theirs.userns) {
        let kernel = to_kernel_uid(&mine.userns, info.uid).unwrap_or(u32::MAX);
        info.uid = uid_munged(&theirs.userns, kernel);
    }
    info
}

/// One target of a call: permission, the init rule, signal 0, the send.
fn send_checked(
    ctx: &ThreadContext,
    target: &Arc<Process>,
    thread: Option<&Arc<Thread>>,
    info: SigInfo,
) -> SysResult<()> {
    let signo = info.signo;
    let creds = match thread {
        Some(t) => t.creds.get(),
        None => target.credentials(),
    };
    if !may_signal(ctx, target, &creds, signo) {
        return Err(Errno::EPERM);
    }
    if signo == 0 || init_drops(ctx, target, thread.map(|t| &**t), signo) {
        return Ok(());
    }
    let info = translated(ctx, target, info);
    match thread {
        Some(t) => send_thread(&ctx.kernel, target, t, info, false),
        None => send_process(&ctx.kernel, target, info, false),
    }?;
    // A thread of the killed process that sleeps on in a killable sleep of the guest is ended in
    // its place; a `SIGKILL` to one thread counts as its process's.
    if signo == SIGKILL {
        crate::proc::end_in_place(&ctx.kernel, target);
    }
    Ok(())
}

fn valid_signal(signo: i32) -> bool {
    (0..=SIGMAX as i32).contains(&signo)
}

/// The process a positive ID of the caller's namespace names: a process ID, or any thread's ID.
fn lookup_process(ctx: &ThreadContext, pid: i32) -> Option<Arc<Process>> {
    let global = ctx.process.pidns().global_id(pid)?;
    let (p, t) = {
        let table = ctx.kernel.table.lock();
        (
            table.process(global).cloned(),
            table.thread(global).cloned(),
        )
    };
    p.or_else(|| t.and_then(|t| t.process()))
}

/// The thread of a positive ID of the caller's namespace, with its process.
fn lookup_thread(ctx: &ThreadContext, tid: i32) -> Option<(Arc<Thread>, Arc<Process>)> {
    let global = ctx.process.pidns().global_id(tid)?;
    let t = ctx.kernel.table.lock().thread(global).cloned()?;
    let p = t.process()?;
    Some((t, p))
}

/// Every process in the table.
fn all_processes(ctx: &ThreadContext) -> Vec<Arc<Process>> {
    ctx.kernel.table.lock().processes().cloned().collect()
}

fn group_members(ctx: &ThreadContext, pgid: i32) -> Vec<Arc<Process>> {
    all_processes(ctx)
        .into_iter()
        .filter(|p| p.state.lock().pgid == pgid)
        .filter(|p| ctx.process.pidns().local_id(p.id()).is_some())
        .collect()
}

/// Sends to every member; success if any send succeeded, else the last error.
fn send_group(ctx: &ThreadContext, members: &[Arc<Process>], info: SigInfo) -> SysResult<()> {
    if members.is_empty() {
        return Err(Errno::ESRCH);
    }
    let mut ok = false;
    let mut last = Errno::ESRCH;
    for p in members {
        match send_checked(ctx, p, None, info) {
            Ok(()) => ok = true,
            Err(e) => last = e,
        }
    }
    if ok { Ok(()) } else { Err(last) }
}

fn user_info(ctx: &ThreadContext, signo: u32, code: i32) -> SigInfo {
    SigInfo::sent(signo, code, 0, ctx.creds().ruid)
}

/// `kill(pid, sig)`.
pub(crate) fn kill(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    let sig = ctx.arg_i32(1);
    let check = |sig: i32| {
        if valid_signal(sig) {
            Ok(sig as u32)
        } else {
            Err(Errno::EINVAL)
        }
    };
    if pid > 0 {
        let target = lookup_process(ctx, pid).ok_or(Errno::ESRCH)?;
        let signo = check(sig)?;
        send_checked(ctx, &target, None, user_info(ctx, signo, SI_USER))?;
        return Ok(0);
    }
    if pid == -1 {
        let me = &ctx.process;
        let ns = Arc::clone(me.pidns());
        let targets: Vec<Arc<Process>> = all_processes(ctx)
            .into_iter()
            .filter(|p| !Arc::ptr_eq(p, me))
            .filter(|p| matches!(ns.local_id(p.id()), Some(id) if id != 1))
            .filter(|p| p.state.lock().zombie.is_none())
            .collect();
        if targets.is_empty() {
            return Err(Errno::ESRCH);
        }
        let signo = check(sig)?;
        let info = user_info(ctx, signo, SI_USER);
        let mut answer = Ok(());
        for p in &targets {
            match send_checked(ctx, p, None, info) {
                Err(e) if e == Errno::EPERM => {}
                other => answer = other,
            }
        }
        answer?;
        return Ok(0);
    }
    if pid == i32::MIN {
        return Err(Errno::ESRCH);
    }
    let pgid = if pid == 0 {
        ctx.process.state.lock().pgid
    } else {
        ctx.process.pidns().global_id(-pid).ok_or(Errno::ESRCH)?
    };
    let members = group_members(ctx, pgid);
    if members.is_empty() {
        return Err(Errno::ESRCH);
    }
    let signo = check(sig)?;
    send_group(ctx, &members, user_info(ctx, signo, SI_USER))?;
    Ok(0)
}

fn thread_kill(ctx: &mut ThreadContext, tgid: Option<i32>, tid: i32, sig: i32) -> SysResult<u64> {
    if tid <= 0 {
        return Err(Errno::EINVAL);
    }
    let (thread, process) = lookup_thread(ctx, tid).ok_or(Errno::ESRCH)?;
    if let Some(tgid) = tgid
        && ctx.process.pidns().local_id(process.id()) != Some(tgid)
    {
        return Err(Errno::ESRCH);
    }
    if !valid_signal(sig) {
        return Err(Errno::EINVAL);
    }
    let info = user_info(ctx, sig as u32, SI_TKILL);
    send_checked(ctx, &process, Some(&thread), info)?;
    Ok(0)
}

/// `tkill(tid, sig)`.
pub(crate) fn tkill(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tid, sig) = (ctx.arg_i32(0), ctx.arg_i32(1));
    thread_kill(ctx, None, tid, sig)
}

/// `tgkill(tgid, tid, sig)`.
pub(crate) fn tgkill(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tgid, tid, sig) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg_i32(2));
    if tgid <= 0 {
        return Err(Errno::EINVAL);
    }
    thread_kill(ctx, Some(tgid), tid, sig)
}

/// Whether a written info may name its target: a code of 0 or more, or `SI_TKILL`, only for the
/// calling thread's own ID.
fn own_id_rule(ctx: &ThreadContext, info: &SigInfo, named: i32) -> SysResult<()> {
    let own = ctx.process.pidns().local_id(ctx.thread.id());
    if (info.code >= 0 || info.code == SI_TKILL) && own != Some(named) {
        return Err(Errno::EPERM);
    }
    Ok(())
}

fn read_info(ctx: &ThreadContext, addr: u64, signo: u32) -> SysResult<SigInfo> {
    let mut b = [0u8; SIGINFO_SIZE];
    read_bytes(ctx, addr, &mut b)?;
    Ok(SigInfo::queued(signo, &b))
}

/// `rt_sigqueueinfo(tgid, sig, info)`.
pub(crate) fn rt_sigqueueinfo(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tgid, sig, uinfo) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg(2));
    let info = read_info(ctx, uinfo, sig as u32)?;
    own_id_rule(ctx, &info, tgid)?;
    if tgid <= 0 {
        return Err(Errno::ESRCH);
    }
    let target = lookup_process(ctx, tgid).ok_or(Errno::ESRCH)?;
    if !valid_signal(sig) {
        return Err(Errno::EINVAL);
    }
    send_checked(ctx, &target, None, info)?;
    Ok(0)
}

/// `rt_tgsigqueueinfo(tgid, tid, sig, info)`.
pub(crate) fn rt_tgsigqueueinfo(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tgid, tid, sig, uinfo) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg_i32(2), ctx.arg(3));
    let info = read_info(ctx, uinfo, sig as u32)?;
    if tgid <= 0 || tid <= 0 {
        return Err(Errno::EINVAL);
    }
    own_id_rule(ctx, &info, tid)?;
    let (thread, process) = lookup_thread(ctx, tid).ok_or(Errno::ESRCH)?;
    if ctx.process.pidns().local_id(process.id()) != Some(tgid) {
        return Err(Errno::ESRCH);
    }
    if !valid_signal(sig) {
        return Err(Errno::EINVAL);
    }
    send_checked(ctx, &process, Some(&thread), info)?;
    Ok(0)
}

/// What a pidfd names.
#[derive(Clone, Debug)]
pub enum PidfdTarget {
    /// A process (a pidfd of a process, or a `/proc/<pid>` directory).
    Process(Arc<Process>),
    /// A thread (a pidfd of `PIDFD_THREAD`), with its process when it leads none.
    Thread(Arc<Thread>, Option<Arc<Process>>),
}

/// The target of a descriptor: a pidfd, else `EBADF`.
fn pidfd_target(ctx: &mut ThreadContext, fd: i32) -> SysResult<PidfdTarget> {
    let file = crate::fs::fd::file(ctx, fd)?;
    crate::proc::pidfd::signal_target_of(&file).ok_or(Errno::EBADF)
}

/// `pidfd_send_signal(fd, sig, info, flags)`.
pub(crate) fn pidfd_send_signal(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, sig, uinfo, flags) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg(2), ctx.arg_u32(3));
    let known = PIDFD_SIGNAL_THREAD | PIDFD_SIGNAL_THREAD_GROUP | PIDFD_SIGNAL_PROCESS_GROUP;
    if flags & !known != 0 || flags.count_ones() > 1 {
        return Err(Errno::EINVAL);
    }
    let target = pidfd_target(ctx, fd)?;
    send_to_pidfd(ctx, target, sig, uinfo, flags)
}

/// The steps of `pidfd_send_signal` after the descriptor named its target.
pub fn send_to_pidfd(
    ctx: &mut ThreadContext,
    target: PidfdTarget,
    sig: i32,
    uinfo: u64,
    flags: u32,
) -> SysResult<u64> {
    let scope = match (flags, &target) {
        (0, PidfdTarget::Thread(..)) => PIDFD_SIGNAL_THREAD,
        (0, PidfdTarget::Process(_)) => PIDFD_SIGNAL_THREAD_GROUP,
        (f, _) => f,
    };
    let process = match &target {
        PidfdTarget::Process(p) => Some(Arc::clone(p)),
        PidfdTarget::Thread(t, _) => t.process(),
    };
    if let Some(p) = &process
        && ctx.process.pidns().local_id(p.id()).is_none()
    {
        return Err(Errno::EINVAL);
    }
    let info = if uinfo != 0 {
        let mut b = [0u8; SIGINFO_SIZE];
        read_bytes(ctx, uinfo, &mut b)?;
        let info = SigInfo::queued(sig as u32, &b);
        if i32::from_ne_bytes([b[0], b[1], b[2], b[3]]) != sig {
            return Err(Errno::EINVAL);
        }
        let own_thread = matches!(&target, PidfdTarget::Thread(t, _) if Arc::ptr_eq(t, &ctx.thread))
            || matches!(&target, PidfdTarget::Process(p) if Arc::ptr_eq(p, &ctx.process)
                && ctx.thread.id() == p.id());
        if (info.code >= 0 || info.code == SI_TKILL)
            && !(own_thread && scope != PIDFD_SIGNAL_PROCESS_GROUP)
        {
            return Err(Errno::EPERM);
        }
        Some(info)
    } else {
        None
    };
    let process = match process {
        Some(p) => p,
        None => return Err(Errno::ESRCH),
    };
    if process.state.lock().reaped && scope != PIDFD_SIGNAL_PROCESS_GROUP {
        return Err(Errno::ESRCH);
    }
    if !valid_signal(sig) {
        return Err(Errno::EINVAL);
    }
    let info = info.unwrap_or_else(|| user_info(ctx, sig as u32, SI_USER));
    match scope {
        PIDFD_SIGNAL_PROCESS_GROUP => {
            let pgid = process.id();
            let members = group_members(ctx, pgid);
            send_group(ctx, &members, info)?;
        }
        PIDFD_SIGNAL_THREAD => {
            let thread = match &target {
                PidfdTarget::Thread(t, _) => Some(Arc::clone(t)),
                PidfdTarget::Process(p) => p.threads().into_iter().next(),
            };
            let Some(thread) = thread else {
                return if may_signal(ctx, &process, &process.credentials(), sig as u32) {
                    Ok(0)
                } else {
                    Err(Errno::EPERM)
                };
            };
            if !thread.alive() {
                return Err(Errno::ESRCH);
            }
            if process.state.lock().zombie.is_some() {
                return Ok(0);
            }
            send_checked(ctx, &process, Some(&thread), info)?;
        }
        _ => {
            if !may_signal(ctx, &process, &process.credentials(), sig as u32) {
                return Err(Errno::EPERM);
            }
            if process.state.lock().zombie.is_some() {
                return Ok(0);
            }
            send_checked(ctx, &process, None, info)?;
        }
    }
    Ok(0)
}
