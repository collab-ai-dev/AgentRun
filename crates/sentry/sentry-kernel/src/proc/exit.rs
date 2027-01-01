//! `exit` and `exit_group`, the end of a thread and of a process, re-parenting and reaping.
//!
//! A group exit marks the process exiting with its status (the first wins) and interrupts every
//! thread. When every thread calls `exit`, the process's status is the code of the last thread to
//! begin its exit. The last thread's end makes the process a zombie: its memory goes first, its
//! children go to an heir, and its parent hears of the end, or the sentry's process 1 reaps it at
//! once with an `Exited` event.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::ThreadContext;
use crate::kernel::{Kernel, KernelEvent};
use crate::lock::Lock;
use crate::mm::AddressMap;
use crate::platform::{SysResult, Usage};
use crate::signals::{
    CLD_DUMPED, CLD_EXITED, CLD_KILLED, CLD_STOPPED, SIGCHLD, SIGCONT, SIGHUP, SIGKILL, SigInfo,
};
use crate::sys::{CallTable, nr};
use crate::task::{ExitStatus, PidNamespace, Process, Thread};
use crate::{fs, futex, ipc, net, pseudo, signals, time};

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::EXIT, exit);
    table.handle(nr::EXIT_GROUP, exit_group_call);
}

/// `exit`: the thread ends with `code & 0xff`. One hold of the state lock marks its begun exit
/// and looks at the others: the thread that finds every other one begun sets the status.
pub fn exit(ctx: &mut ThreadContext) -> SysResult<u64> {
    let code = ctx.arg_i32(0) & 0xff;
    {
        let mut s = ctx.process.state.lock();
        ctx.thread.proc.exit_begun.store(true, Ordering::SeqCst);
        let all = s
            .threads
            .iter()
            .all(|t| t.proc.exit_begun.load(Ordering::SeqCst));
        if all {
            s.proc.exit_status = Some(ExitStatus::Exited(code));
        }
    }
    ctx.result.ends = true;
    Ok(0)
}

/// `exit_group`.
pub fn exit_group_call(ctx: &mut ThreadContext) -> SysResult<u64> {
    let code = ctx.arg_i32(0) & 0xff;
    exit_group(ctx, ExitStatus::Exited(code));
    Ok(0)
}

/// Ends a process from outside (a `SIGKILL`): marks it exiting with `status`, computes its
/// attention flag, and interrupts every thread after the state lock is released.
pub fn kill_process(kernel: &Kernel, process: &Arc<Process>, status: ExitStatus) {
    let threads = {
        let mut s = process.state.lock();
        if s.exiting.is_none() && s.zombie.is_none() {
            s.exiting = Some(status);
        }
        process.update_attention(&s);
        s.threads.clone()
    };
    for t in threads {
        t.interrupt(&**kernel.host(), kernel.log());
    }
}

/// A group exit of the calling thread's process: every thread ends, this one after its call.
pub fn exit_group(ctx: &mut ThreadContext, status: ExitStatus) {
    let threads = {
        let mut s = ctx.process.state.lock();
        if s.exiting.is_none() && s.zombie.is_none() {
            s.exiting = Some(status);
        }
        ctx.process.update_attention(&s);
        s.threads.clone()
    };
    for t in threads.iter().filter(|t| !Arc::ptr_eq(t, &ctx.thread)) {
        t.interrupt(&**ctx.kernel.host(), ctx.kernel.log());
    }
    // A thread that sleeps on in a killable sleep of the guest is ended in its place.
    if threads.len() > 1 {
        drop(threads);
        super::in_place::end_in_place(&ctx.kernel, &ctx.process);
    }
    ctx.result.ends = true;
}

/// The thread's end, when it holds its end word: it releases its `vfork` parent, clears its
/// child-TID word, leaves its process and the table; the last thread makes the process a zombie.
pub fn thread_end(ctx: &mut ThreadContext) {
    // 2. The `vfork` parent.
    super::release_vfork(ctx);
    // 3. The robust list, the child-TID word and its waiter.
    let tid = ctx.process.pidns().local_id(ctx.thread.id()).unwrap_or(0);
    futex::thread_exit(&ctx.kernel, &ctx.thread, &ctx.space, tid as u32);
    // 4. The descriptor table, before the parent can hear of the end; then the hang-ups its
    //    last closes queued.
    fs::end_thread_files(ctx);
    pseudo::deliver_hangups(&ctx.kernel);
    // The thread's one read of its own usage: its CPU time, its context switches, its most
    // resident memory.
    // The most resident memory is the space's, not the sentry thread's.
    let counts = match ctx.kernel.host().own_usage() {
        Ok(u) => EndCounts::Own(Usage {
            maxrss_kb: time::maxrss_kb(&ctx.process, &*ctx.space),
            ..u
        }),
        Err(_) => EndCounts::Kept,
    };
    end_thread_with(&ctx.kernel, &ctx.process, &ctx.thread, counts);
}

/// What a thread's end adds to its process's ended counts.
#[derive(Clone, Copy, Debug)]
pub enum EndCounts {
    /// The thread's own read of its usage at its own end; the rule that no read goes back runs
    /// on it under the state lock, after any reader of the process's time.
    Own(Usage),
    /// What another thread read at its claim, for an end in the thread's place.
    Claim(super::in_place::ClaimRead),
    /// No read: the thread's last answer.
    Kept,
}

/// Steps 5 to 8 of a thread's end.
pub fn end_thread(kernel: &Kernel, process: &Arc<Process>, thread: &Arc<Thread>) {
    end_thread_with(kernel, process, thread, EndCounts::Kept);
}

/// [`end_thread`], with the CPU time and I/O counts that another thread read at its claim when it
/// makes this thread's end in its place: they go to the process's ended counts in the same hold
/// of the state lock that takes the thread off its list.
pub fn end_thread_counted(
    kernel: &Kernel,
    process: &Arc<Process>,
    thread: &Arc<Thread>,
    read: Option<super::in_place::ClaimRead>,
) {
    let counts = read.map_or(EndCounts::Kept, EndCounts::Claim);
    end_thread_with(kernel, process, thread, counts);
}

/// [`end_thread`] with the counts the end adds to the process: the CPU time, the context
/// switches, the most resident memory and the I/O counts go to the process's ended counts in the
/// same hold of the state lock that takes the thread off its list, so a reader of the process's
/// time counts the thread once.
pub fn end_thread_with(
    kernel: &Kernel,
    process: &Arc<Process>,
    thread: &Arc<Thread>,
    counts: EndCounts,
) {
    thread.set_alive(false);
    let tid = thread.id();
    let leader = tid == process.id();
    // The address map's peak as its reads left it: the process keeps it past the map.
    let peak_kb = process
        .mm
        .map
        .get()
        .lock()
        .peak_resident
        .saturating_mul(crate::mm::record::PAGE / 1024);
    let (ended, exec_waiter, stopped) = {
        let mut s = process.state.lock();
        s.threads.retain(|t| !Arc::ptr_eq(t, thread));
        thread.stop_pending.store(false, Ordering::SeqCst);
        let (cpu, switches, maxrss) = match counts {
            EndCounts::Own(u) => (
                thread.kept_times((u.user_ns, u.sys_ns)),
                [u.voluntary_switches, u.involuntary_switches],
                u.maxrss_kb,
            ),
            EndCounts::Claim(r) => (r.cpu, [0; 2], 0),
            EndCounts::Kept => (thread.last_times(), [0; 2], 0),
        };
        s.ended_user_ns = s.ended_user_ns.saturating_add(cpu.0);
        s.ended_sys_ns = s.ended_sys_ns.saturating_add(cpu.1);
        s.ended_run_ns = s.ended_run_ns.saturating_add(thread.ended_runtime());
        s.ended_maxrss_kb = s.ended_maxrss_kb.max(maxrss).max(peak_kb);
        for (sum, n) in s.ended_switches.iter_mut().zip(switches) {
            *sum = sum.saturating_add(n);
        }
        s.ended_io = {
            let host = &**kernel.host();
            let io = match counts {
                EndCounts::Claim(r) => {
                    thread.io_counts.page_owner.store(0, Ordering::Relaxed);
                    r.io
                }
                _ => thread.io_counts.finish(host),
            };
            let mut sum = s.ended_io;
            for (a, b) in sum.iter_mut().zip(io) {
                *a = a.saturating_add(b);
            }
            sum
        };
        let exec_tid = s.exec_tid;
        let waiter = if exec_tid != 0 {
            s.threads.iter().find(|t| t.id() == exec_tid).cloned()
        } else {
            None
        };
        if leader && !s.threads.is_empty() {
            s.leader_ended = true;
        }
        let ended = if s.threads.is_empty() && s.zombie.is_none() {
            let status = s
                .exiting
                .or(s.proc.exit_status)
                .unwrap_or(ExitStatus::Exited(0));
            s.zombie = Some(status);
            Some(status)
        } else {
            None
        };
        // A thread that ends counts for a group stop: the stop may complete now.
        let stopped = if ended.is_none() && s.exiting.is_none() {
            let told = signals::stop_check(&mut s);
            process.update_attention(&s);
            told
        } else {
            None
        };
        (ended, waiter, stopped)
    };
    // Its namespaces, before anybody hears of the end; the thread itself may live on in a
    // context that has yet to return.
    super::ns::leave(thread);
    // A thread may hold the last reference of a file: it goes with the table's lock free.
    let gone = kernel.table.lock().remove_thread(tid);
    drop(gone);
    let host = kernel.host();
    thread.proc.pidfd.ended(&**host);
    if leader {
        *process.proc.leader_pidfd.lock() = Some(Arc::clone(&thread.proc.pidfd));
    } else {
        process.pidns().detach(tid);
        thread.proc.pidfd.reaped(&**host);
    }
    if let Some(w) = exec_waiter {
        w.wake(&**kernel.host());
    }
    if let Some(signo) = stopped {
        signals::notify_parent(kernel, process, CLD_STOPPED, signo as i32);
    }
    if let Some(status) = ended {
        process_end(kernel, process, status);
    } else {
        creator_ended(kernel, process, tid);
    }
}

/// A thread of a process that lives on ended: the children it created pass to another live
/// thread, and each that set a parent-death signal gets it, as the kernel sends it when the
/// creating thread exits.
fn creator_ended(kernel: &Kernel, process: &Arc<Process>, tid: i32) {
    let (heir, children) = {
        let s = process.state.lock();
        let heir = s.threads.first().map_or(0, |t| t.id());
        (heir, s.children.clone())
    };
    let mut deaths = Vec::new();
    for c in children {
        let mut cs = c.state.lock();
        if cs.creator_tid != tid || cs.zombie.is_some() {
            continue;
        }
        cs.creator_tid = heir;
        if cs.pdeath_signal != 0 {
            deaths.push((Arc::clone(&c), cs.pdeath_signal));
        }
    }
    for (c, signo) in deaths {
        let info = SigInfo::sent(signo, signals::SI_USER, 0, 0);
        let _ = signals::send_process(kernel, &c, info, false);
    }
}

/// A process whose last thread ended: its memory goes, its timers and its undo record end, its
/// pidfds read, its children go to an heir (a namespace's init kills the namespace first), the
/// groups it may orphan and its session's terminal hear of it, and its parent hears of the end;
/// a child of the sentry's process 1 is reaped at once.
pub fn process_end(kernel: &Kernel, process: &Arc<Process>, status: ExitStatus) {
    time::end_timers(kernel, process);
    let old = process
        .mm
        .map
        .replace(Arc::new(Lock::new(AddressMap::default())));
    drop(old);
    ipc::let_go_undo(kernel, process);
    process.proc.pidfd.ended(&**kernel.host());
    if signals::is_ns_init(process) {
        kill_namespace(kernel, process.pidns());
    }
    let orphan_candidates = orphan_candidates(kernel, process);
    reparent_children(kernel, process);
    for pgid in orphan_candidates {
        hang_up_orphaned(kernel, pgid);
    }
    leave_session(kernel, process);
    let (parent, held) = {
        let s = process.state.lock();
        (s.parent.upgrade(), s.held_for_tracer)
    };
    // A tracer of the first thread in another process hears first.
    if held {
        return;
    }
    match parent {
        Some(p) if !Arc::ptr_eq(&p, kernel.init()) => notify_parent(kernel, &p, process, status),
        _ => {
            reap(kernel, process);
            kernel.emit(KernelEvent::Exited {
                pid: process.id(),
                status,
            });
        }
    }
}

/// The end of a namespace's init: the namespace is dead (it took its mark at the init's detach
/// or takes it now) and every member, in it or below it, is killed.
fn kill_namespace(kernel: &Kernel, ns: &Arc<PidNamespace>) {
    ns.mark_init_ended();
    let members: Vec<Arc<Process>> = kernel
        .table
        .lock()
        .processes()
        .filter(|p| p.pidns().is_or_below(ns))
        .cloned()
        .collect();
    let killed = ExitStatus::Signaled {
        signo: SIGKILL,
        core: false,
    };
    for p in members {
        let alive = p.state.lock().zombie.is_none();
        if alive {
            let info = SigInfo::sent(SIGKILL, signals::SI_KERNEL, 0, 0);
            let _ = signals::send_process(kernel, &p, info, false);
            kill_process(kernel, &p, killed);
            super::in_place::end_in_place(kernel, &p);
        }
    }
}

/// The groups an ending process may orphan, looked at only once any process ever stopped: the
/// group of each child in another group of the process's session, and the process's own group
/// when its parent is in another group of the session.
fn orphan_candidates(kernel: &Kernel, process: &Arc<Process>) -> Vec<i32> {
    if !kernel.signals.any_stopped.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let (pgid, sid, parent, children) = {
        let s = process.state.lock();
        (s.pgid, s.sid, s.parent.upgrade(), s.children.clone())
    };
    let mut groups = Vec::new();
    for c in &children {
        let (cpgid, csid) = {
            let cs = c.state.lock();
            (cs.pgid, cs.sid)
        };
        if cpgid != pgid && csid == sid && !groups.contains(&cpgid) {
            groups.push(cpgid);
        }
    }
    if let Some(p) = parent
        && !Arc::ptr_eq(&p, kernel.init())
    {
        let (ppgid, psid) = {
            let ps = p.state.lock();
            (ps.pgid, ps.sid)
        };
        if ppgid != pgid && psid == sid && !groups.contains(&pgid) {
            groups.push(pgid);
        }
    }
    groups
}

/// A group that the end left orphaned with a stopped member: `SIGHUP`, then `SIGCONT`, to every
/// member, from the kernel.
fn hang_up_orphaned(kernel: &Kernel, pgid: i32) {
    if !pseudo::pty::orphaned(kernel, pgid) {
        return;
    }
    let members = crate::io::sig::group_members(kernel, pgid);
    let stopped = members.iter().any(|p| p.state.lock().signals.stopped());
    if !stopped {
        return;
    }
    for signo in [SIGHUP, SIGCONT] {
        for p in &members {
            let info = SigInfo::sent(signo, signals::SI_KERNEL, 0, 0);
            let _ = signals::send_process(kernel, p, info, false);
        }
    }
}

/// A session leader that ends with a controlling terminal: `SIGHUP` to the terminal's live
/// foreground group, and the terminal leaves the session.
fn leave_session(kernel: &Kernel, process: &Arc<Process>) {
    let (sid, tty) = {
        let s = process.state.lock();
        (s.sid, s.pseudo.tty.clone())
    };
    let Some(t) = tty else {
        return;
    };
    if sid != process.id() || t.session() != sid {
        return;
    }
    let fg = t.live_foreground();
    if fg > 0 {
        for p in crate::io::sig::group_members(kernel, fg) {
            let info = SigInfo::sent(SIGHUP, signals::SI_KERNEL, 0, 0);
            let _ = signals::send_process(kernel, &p, info, false);
        }
    }
    pseudo::pty::leave_session(kernel, sid, &t);
}

/// The heir of an ending process's children: the nearest living subreaper in the same PID
/// namespace, else the namespace's init, else the sentry's process 1.
fn heir_of(kernel: &Kernel, process: &Arc<Process>) -> Arc<Process> {
    let mut up = process.state.lock().parent.upgrade();
    while let Some(p) = up {
        if Arc::ptr_eq(&p, kernel.init()) {
            break;
        }
        let (subreaper, alive, next) = {
            let s = p.state.lock();
            (s.subreaper, s.zombie.is_none(), s.parent.upgrade())
        };
        if subreaper && alive && Arc::ptr_eq(p.pidns(), process.pidns()) {
            return p;
        }
        up = next;
    }
    let ns = process.pidns();
    if !ns.is_first()
        && let Some(init_id) = ns.global_id(1)
        && init_id != process.id()
    {
        let found = kernel.table.lock().process(init_id).cloned();
        if let Some(p) = found
            && p.state.lock().zombie.is_none()
        {
            return p;
        }
    }
    Arc::clone(kernel.init())
}

/// Hands the children of an ending process to its heir. An adopted child's exit signal becomes
/// `SIGCHLD`; one that is already a zombie tells its new parent now.
fn reparent_children(kernel: &Kernel, process: &Arc<Process>) {
    let children = std::mem::take(&mut process.state.lock().children);
    if children.is_empty() {
        return;
    }
    let heir = heir_of(kernel, process);
    let creator = heir.threads().first().map_or(0, |t| t.id());
    let mut zombies = Vec::new();
    let mut deaths = Vec::new();
    {
        let mut hs = heir.state.lock();
        for c in children {
            {
                let mut cs = c.state.lock();
                cs.parent = Arc::downgrade(&heir);
                cs.exit_signal = SIGCHLD;
                cs.creator_tid = creator;
                c.set_parent_id(heir.id());
                if let Some(st) = cs.zombie
                    && !cs.reaped
                {
                    zombies.push((Arc::clone(&c), st));
                } else if cs.pdeath_signal != 0 {
                    deaths.push((Arc::clone(&c), cs.pdeath_signal));
                }
            }
            hs.children.push(c);
        }
    }
    // Each living child's parent-death signal, sent with no lock held.
    for (c, signo) in deaths {
        let info = SigInfo::sent(signo, signals::SI_USER, 0, 0);
        let _ = signals::send_process(kernel, &c, info, false);
    }
    for (c, st) in zombies {
        if Arc::ptr_eq(&heir, kernel.init()) {
            reap(kernel, &c);
            kernel.emit(KernelEvent::Exited {
                pid: c.id(),
                status: st,
            });
        } else {
            notify_parent(kernel, &heir, &c, st);
        }
    }
}

/// The parent hears of a child's end: by `SIGCHLD` when that is the child's exit signal or the
/// parent ran an exec since it made the child, by the child's own exit signal otherwise, and by
/// nothing for an exit signal of 0; its waiters wake. A parent that ignores `SIGCHLD` or set
/// `SA_NOCLDWAIT` reaps the child at once, and no signal is sent.
fn notify_parent(kernel: &Kernel, parent: &Arc<Process>, child: &Arc<Process>, status: ExitStatus) {
    let action = signals::action_of(parent, SIGCHLD);
    if action.handler == signals::SIG_IGN || action.flags & signals::SA_NOCLDWAIT != 0 {
        reap(kernel, child);
        parent.signals.waiters.wake(&**kernel.host());
        return;
    }
    let (signal, parent_exec) = {
        let s = child.state.lock();
        (s.exit_signal, s.parent_exec_count)
    };
    let (code, value) = match status {
        ExitStatus::Exited(c) => (CLD_EXITED, c & 0xff),
        ExitStatus::Signaled { signo, core } => {
            (if core { CLD_DUMPED } else { CLD_KILLED }, signo as i32)
        }
    };
    if signal == SIGCHLD || parent.exec_count() != parent_exec {
        signals::notify_parent(kernel, child, code, value);
        return;
    }
    if signal != 0 {
        let pid = parent.pidns().local_id(child.id()).unwrap_or(0);
        let info = SigInfo::child(signal, code, pid, child.credentials().ruid, value);
        let _ = signals::send_process(kernel, parent, info, false);
    }
    parent.signals.waiters.wake(&**kernel.host());
}

/// The tracer of a process's first thread reaped its end, or went: the parent hears of the end
/// now (a child of the sentry's process 1 is reaped).
pub fn release_held(kernel: &Kernel, process: &Arc<Process>) {
    let (parent, zombie) = {
        let mut s = process.state.lock();
        if !s.held_for_tracer {
            return;
        }
        s.held_for_tracer = false;
        (s.parent.upgrade(), s.zombie)
    };
    let Some(status) = zombie else {
        return;
    };
    match parent {
        Some(p) if !Arc::ptr_eq(&p, kernel.init()) => notify_parent(kernel, &p, process, status),
        _ => {
            reap(kernel, process);
            kernel.emit(KernelEvent::Exited {
                pid: process.id(),
                status,
            });
        }
    }
}

/// Takes a zombie out of the table, its namespace and its parent's children. Its pidfds hang
/// up; a terminal whose foreground group it was the last member of marks the group gone; a look
/// over the files in flight runs when one was asked for.
pub fn reap(kernel: &Kernel, process: &Arc<Process>) {
    let (parent, pgid, tty) = {
        let mut s = process.state.lock();
        s.reaped = true;
        (s.parent.upgrade(), s.pgid, s.pseudo.tty.clone())
    };
    let pid = process.id();
    let gone = kernel.table.lock().remove_process(pid);
    drop(gone);
    process.pidns().detach(pid);
    let parent = parent.unwrap_or_else(|| Arc::clone(kernel.init()));
    parent
        .state
        .lock()
        .children
        .retain(|c| !Arc::ptr_eq(c, process));
    process.proc.pidfd.reaped(&**kernel.host());
    let leader = process.proc.leader_pidfd.lock().take();
    if let Some(n) = leader {
        n.reaped(&**kernel.host());
    }
    if let Some(t) = tty
        && t.foreground() == pgid
        && !kernel
            .table
            .lock()
            .processes()
            .any(|p| p.state.lock().pgid == pgid)
    {
        t.foreground_gone();
    }
    net::reaped(kernel);
}

/// A spawn whose job failed: the process ends with status 127 (no call of it ran), its thread
/// leaves the table, and its namespace forgets it; no event is sent, since none started.
pub fn end_unstarted(kernel: &Kernel, process: &Arc<Process>, thread: &Arc<Thread>) {
    thread.set_alive(false);
    {
        let mut s = process.state.lock();
        s.threads.clear();
        s.zombie = Some(ExitStatus::Exited(127));
    }
    {
        let mut t = kernel.table.lock();
        drop(t.remove_thread(thread.id()));
    }
    reap(kernel, process);
    kernel.table.lock().give_back(process.id());
}
