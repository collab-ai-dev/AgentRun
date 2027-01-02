//! `clone`, `clone3`, `fork` and `vfork`: the checks in the kernel's order, the new task, its
//! start on a sentry thread, and a `vfork` parent's wait.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::VforkDone;
use super::ns::{self, Made};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::mm;
use crate::platform::{CLOCK_BOOTTIME, Errno, Regs, Space, SysResult};
use crate::run::run;
use crate::signals::SIGCHLD;
use crate::sys::{CallTable, nr};
use crate::task::cred::{CAP_SYS_ADMIN, CAP_SYS_RESOURCE};
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_CPU, RLIMIT_NPROC};
use crate::task::thread::WORK_SECCOMP_MASK;
use crate::task::{PidNamespace, Process, ProcessInit, ProcessState, Thread, ThreadInit};
use crate::wait::{WaitEnd, Watch};
use crate::{ptrace, signals, time};

pub const CSIGNAL: u64 = 0xff;
pub const CLONE_VM: u64 = 0x100;
pub const CLONE_FS: u64 = 0x200;
pub const CLONE_FILES: u64 = 0x400;
pub const CLONE_SIGHAND: u64 = 0x800;
pub const CLONE_PIDFD: u64 = 0x1000;
pub const CLONE_PTRACE: u64 = 0x2000;
pub const CLONE_VFORK: u64 = 0x4000;
pub const CLONE_PARENT: u64 = 0x8000;
pub const CLONE_THREAD: u64 = 0x1_0000;
pub const CLONE_NEWNS: u64 = 0x2_0000;
pub const CLONE_SYSVSEM: u64 = 0x4_0000;
pub const CLONE_SETTLS: u64 = 0x8_0000;
pub const CLONE_PARENT_SETTID: u64 = 0x10_0000;
pub const CLONE_CHILD_CLEARTID: u64 = 0x20_0000;
pub const CLONE_DETACHED: u64 = 0x40_0000;
pub const CLONE_UNTRACED: u64 = 0x80_0000;
pub const CLONE_CHILD_SETTID: u64 = 0x100_0000;
pub const CLONE_NEWCGROUP: u64 = 0x200_0000;
pub const CLONE_NEWUTS: u64 = 0x400_0000;
pub const CLONE_NEWIPC: u64 = 0x800_0000;
pub const CLONE_NEWUSER: u64 = 0x1000_0000;
pub const CLONE_NEWPID: u64 = 0x2000_0000;
pub const CLONE_NEWNET: u64 = 0x4000_0000;
pub const CLONE_IO: u64 = 0x8000_0000;
pub const CLONE_CLEAR_SIGHAND: u64 = 0x1_0000_0000;
pub const CLONE_INTO_CGROUP: u64 = 0x2_0000_0000;
pub const CLONE_NEWTIME: u64 = 0x80;

/// Every namespace flag.
pub const CLONE_NEWALL: u64 = CLONE_NEWNS
    | CLONE_NEWCGROUP
    | CLONE_NEWUTS
    | CLONE_NEWIPC
    | CLONE_NEWUSER
    | CLONE_NEWPID
    | CLONE_NEWNET;
/// The flags the sentry serves.
pub const CLONE_KNOWN: u64 = CSIGNAL
    | CLONE_VM
    | CLONE_FS
    | CLONE_FILES
    | CLONE_SIGHAND
    | CLONE_PIDFD
    | CLONE_PTRACE
    | CLONE_VFORK
    | CLONE_PARENT
    | CLONE_THREAD
    | CLONE_SYSVSEM
    | CLONE_SETTLS
    | CLONE_PARENT_SETTID
    | CLONE_CHILD_CLEARTID
    | CLONE_DETACHED
    | CLONE_UNTRACED
    | CLONE_CHILD_SETTID
    | CLONE_IO
    | CLONE_CLEAR_SIGHAND
    | CLONE_NEWALL;

/// The largest `clone3` structure, and the bytes the sentry knows.
pub const CLONE3_MAX: u64 = 4096;
pub const CLONE3_KNOWN: u64 = 88;
pub const CLONE3_MIN: u64 = 64;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::CLONE, clone);
    table.handle(nr::CLONE3, clone3);
    table.handle(nr::FORK, fork);
    table.handle(nr::VFORK, vfork);
}

/// A clone's arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloneArgs {
    pub flags: u64,
    pub pidfd: u64,
    pub child_tid: u64,
    pub parent_tid: u64,
    pub exit_signal: u64,
    /// The child's stack pointer, 0 to keep the caller's.
    pub stack: u64,
    pub tls: u64,
    pub set_tid: Vec<i32>,
    /// The legacy call, whose pidfd and parent-TID words are one.
    pub legacy: bool,
}

/// `fork`: `clone(SIGCHLD)`.
pub fn fork(ctx: &mut ThreadContext) -> SysResult<u64> {
    do_clone(
        ctx,
        CloneArgs {
            exit_signal: u64::from(SIGCHLD),
            legacy: true,
            ..CloneArgs::default()
        },
    )
}

/// `vfork`: `clone(CLONE_VM | CLONE_VFORK | SIGCHLD)`.
pub fn vfork(ctx: &mut ThreadContext) -> SysResult<u64> {
    do_clone(
        ctx,
        CloneArgs {
            flags: CLONE_VM | CLONE_VFORK,
            exit_signal: u64::from(SIGCHLD),
            legacy: true,
            ..CloneArgs::default()
        },
    )
}

/// `clone(flags, stack, parent_tid, child_tid, tls)`: the low 32 bits of the flags.
pub fn clone(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg(0) & 0xffff_ffff;
    let args = CloneArgs {
        flags: flags & !CSIGNAL,
        exit_signal: flags & CSIGNAL,
        stack: ctx.arg(1),
        parent_tid: ctx.arg(2),
        pidfd: ctx.arg(2),
        child_tid: ctx.arg(3),
        tls: ctx.arg(4),
        set_tid: Vec::new(),
        legacy: true,
    };
    do_clone(ctx, args)
}

/// `clone3(args, size)`.
pub fn clone3(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let size = ctx.arg(1);
    if size > CLONE3_MAX {
        return Err(Errno::E2BIG);
    }
    if size < CLONE3_MIN {
        return Err(Errno::EINVAL);
    }
    if size > CLONE3_KNOWN {
        let mut tail = vec![0u8; (size - CLONE3_KNOWN) as usize];
        ctx.space
            .read(addr + CLONE3_KNOWN, &mut tail)
            .map_err(|_| Errno::EFAULT)?;
        if tail.iter().any(|&b| b != 0) {
            return Err(Errno::E2BIG);
        }
    }
    let n = size.min(CLONE3_KNOWN) as usize;
    let mut b = [0u8; CLONE3_KNOWN as usize];
    ctx.space
        .read(addr, &mut b[..n])
        .map_err(|_| Errno::EFAULT)?;
    let w = |i: usize| {
        let mut x = [0u8; 8];
        x.copy_from_slice(&b[i * 8..i * 8 + 8]);
        u64::from_le_bytes(x)
    };
    let (set_tid_addr, set_tid_size) = if size >= 80 { (w(8), w(9)) } else { (0, 0) };
    let exit_signal = w(4);
    if set_tid_size > 32 || (set_tid_addr == 0) != (set_tid_size == 0) {
        return Err(Errno::EINVAL);
    }
    if exit_signal & !CSIGNAL != 0 || exit_signal > 64 {
        return Err(Errno::EINVAL);
    }
    let mut set_tid = Vec::new();
    if set_tid_size > 0 {
        let mut ids = vec![0u8; set_tid_size as usize * 4];
        ctx.space
            .read(set_tid_addr, &mut ids)
            .map_err(|_| Errno::EFAULT)?;
        set_tid = ids
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
    }
    let flags = w(0);
    if flags & (CLONE_DETACHED | CSIGNAL) != 0 || flags & CLONE_NEWTIME != 0 {
        return Err(Errno::EINVAL);
    }
    if exit_signal != 0 && flags & (CLONE_THREAD | CLONE_PARENT) != 0 {
        return Err(Errno::EINVAL);
    }
    let (stack, stack_size) = (w(5), w(6));
    let top = agentrun_aspace_sys::abi::USER_TOP;
    if (stack == 0 && stack_size != 0)
        || (stack != 0 && stack_size == 0)
        || (stack != 0 && (stack >= top || stack_size > top - stack))
    {
        return Err(Errno::EINVAL);
    }
    let args = CloneArgs {
        flags,
        pidfd: w(1),
        child_tid: w(2),
        parent_tid: w(3),
        exit_signal,
        stack: stack.wrapping_add(stack_size),
        tls: w(7),
        set_tid,
        legacy: false,
    };
    do_clone(ctx, args)
}

/// The real user's tasks, for `RLIMIT_NPROC`.
fn over_nproc(ctx: &ThreadContext) -> bool {
    let creds = ctx.creds();
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_NPROC).soft;
    if limit == RLIM_INFINITY
        || creds.ruid == 0
        || creds.has(CAP_SYS_RESOURCE)
        || creds.has(CAP_SYS_ADMIN)
    {
        return false;
    }
    super::tasks_of(ctx, creds.ruid) >= limit
}

/// The checks of a clone, in the kernel's order, then the new task and its start. Answers the
/// child's ID in the caller's namespace.
pub fn do_clone(ctx: &mut ThreadContext, args: CloneArgs) -> SysResult<u64> {
    let f = args.flags;
    // 1.
    if f & CLONE_PIDFD != 0
        && f & CLONE_PARENT_SETTID != 0
        && (args.legacy || args.pidfd == args.parent_tid)
    {
        return Err(Errno::EINVAL);
    }
    // 2.
    if f & !CLONE_KNOWN != 0 {
        return Err(Errno::EINVAL);
    }
    // 3.
    if args.exit_signal > 64 {
        return Err(Errno::EINVAL);
    }
    // 4.
    let ns_init = ctx.process.pidns().local_id(ctx.process.id()) == Some(1)
        && !ctx.process.pidns().is_first();
    if (f & CLONE_CLEAR_SIGHAND != 0 && f & CLONE_SIGHAND != 0)
        || (f & CLONE_PIDFD != 0 && f & (CLONE_THREAD | CLONE_DETACHED) != 0)
        || (f & CLONE_PARENT != 0 && ns_init)
        || (f & CLONE_THREAD != 0 && f & CLONE_SIGHAND == 0)
        || (f & CLONE_SIGHAND != 0 && f & CLONE_VM == 0)
    {
        return Err(Errno::EINVAL);
    }
    // 5.
    if (f & (CLONE_NEWUSER | CLONE_NEWNS) != 0 && f & CLONE_FS != 0)
        || (f & CLONE_NEWUSER != 0 && f & CLONE_THREAD != 0)
    {
        return Err(Errno::EINVAL);
    }
    // 6.
    let base_pidns = ns::pidns_for_children(&ctx.process, &ctx.thread);
    if f & CLONE_THREAD != 0
        && (f & (CLONE_NEWPID | CLONE_NEWUSER) != 0
            || !Arc::ptr_eq(&base_pidns, ctx.process.pidns()))
    {
        return Err(Errno::EINVAL);
    }
    // 7 and 8: a new user namespace, from a caller outside a `chroot`.
    let userns = if f & CLONE_NEWUSER != 0 {
        Some(super::userns::make(ctx)?)
    } else {
        None
    };
    // 9.
    if over_nproc(ctx) {
        return Err(Errno::EAGAIN);
    }
    // 10.
    let creds = ctx.creds();
    if f & CLONE_NEWALL != 0 && f & CLONE_NEWUSER == 0 && !creds.has_own(CAP_SYS_ADMIN) {
        return Err(Errno::EPERM);
    }
    // 11.
    if f & CLONE_NEWIPC != 0 && f & CLONE_SYSVSEM != 0 {
        return Err(Errno::EINVAL);
    }
    // 12.
    if f & CLONE_NEWPID != 0 && ctx.thread.proc.pidns_children.lock().is_some() {
        return Err(Errno::EINVAL);
    }
    // 13.
    if f & CLONE_SETTLS != 0 && args.tls >= agentrun_aspace_sys::abi::USER_TOP {
        return Err(Errno::EPERM);
    }
    // 14.
    if !args.set_tid.is_empty() {
        return Err(Errno::EPERM);
    }
    // 15. The namespaces: the user namespace is made with the others, first.
    let pidns = if f & CLONE_NEWPID != 0 {
        PidNamespace::child(&base_pidns, ctx.kernel.pidns_live())?
    } else {
        base_pidns
    };
    let made = ns::make_namespaces_in(ctx, f, userns)?;
    if f & CLONE_NEWPID != 0 {
        pidns.set_owner(ns::made_owner(ctx, &made));
    }
    // 16.
    let id = ctx.kernel.table.lock().new_id().ok_or(Errno::EAGAIN)?;
    // 17.
    if let Err(e) = pidns.attach(id) {
        ctx.kernel.table.lock().give_back(id);
        return Err(e);
    }
    let undo = |kernel: &Kernel| {
        pidns.give_back(id);
        kernel.table.lock().give_back(id);
    };
    match make_task(ctx, &args, id, &pidns, &made) {
        Ok(local) => Ok(local),
        Err(e) => {
            undo(&ctx.kernel);
            Err(e)
        }
    }
}

/// The new task, entered in the table and started; a failure after the table takes it back.
fn make_task(
    ctx: &mut ThreadContext,
    args: &CloneArgs,
    id: i32,
    pidns: &Arc<PidNamespace>,
    made: &Made,
) -> SysResult<u64> {
    let f = args.flags;
    let kernel = Arc::clone(&ctx.kernel);
    let host = Arc::clone(kernel.host());
    let thread_clone = f & CLONE_THREAD != 0;
    // The address space and the map.
    let parent_map = ctx.process.mm.map.get();
    let (space, mm_part): (Arc<dyn Space>, Option<mm::ProcessPart>) = if thread_clone {
        (ctx.space.handle().map_err(|_| Errno::EAGAIN)?, None)
    } else if f & CLONE_VM != 0 {
        let space = if f & CLONE_VFORK != 0 {
            Arc::clone(&ctx.space)
        } else {
            ctx.space.handle().map_err(|_| Errno::EAGAIN)?
        };
        (
            space,
            Some(mm::ProcessPart::sharing(Arc::clone(&parent_map))),
        )
    } else {
        ctx.space.flush_writes()?;
        let m = parent_map.lock();
        let space = ctx.space.fork()?;
        let copy = m.fork_copy();
        drop(m);
        (space, Some(mm::ProcessPart::with(copy)))
    };
    let start_ns = host
        .clock_gettime(CLOCK_BOOTTIME)
        .map(|(s, ns)| (s.max(0) as u64) * 1_000_000_000 + ns.max(0) as u64)
        .unwrap_or(0);
    // A new user namespace's credentials are the child's.
    let creds = match &made.creds {
        Some(c) => Arc::new(c.clone()),
        None => ctx.creds().to_arc(),
    };
    // The process.
    let process = match mm_part {
        None => Arc::clone(&ctx.process),
        Some(mm_part) => {
            let (parent, creator, exit_signal, parent_exec) = if f & CLONE_PARENT != 0 {
                let s = ctx.process.state.lock();
                (
                    s.parent
                        .upgrade()
                        .unwrap_or_else(|| Arc::clone(kernel.init())),
                    s.creator_tid,
                    s.exit_signal,
                    s.parent_exec_count,
                )
            } else {
                (
                    Arc::clone(&ctx.process),
                    ctx.thread.id(),
                    args.exit_signal as u32,
                    ctx.process.exec_count(),
                )
            };
            let mut state = {
                let s = ctx.process.state.lock();
                let mut n = ProcessState::new(s.pgid, s.sid, s.rlimits);
                // A fork's child is named as the thread that made it.
                n.comm = super::prctl::own_name(ctx, &s);
                n.coredump_filter = s.coredump_filter;
                // The memory's flags go with it: its dump flag and its user namespace.
                n.dumpable = s.dumpable;
                n.mm_userns = s.mm_userns.clone();
                n.oom_score_adj = s.oom_score_adj;
                n.oom_floor = s.oom_floor;
                n.proc.personality = s.proc.personality;
                n.exec.exe = s.exec.exe.clone();
                n.pseudo.tty = s.pseudo.tty.clone();
                n.ipc = crate::ipc::clone_state(&s.ipc, f & CLONE_SYSVSEM != 0);
                n
            };
            state.parent = Arc::downgrade(&parent);
            state.creator_tid = creator;
            state.exit_signal = exit_signal;
            state.parent_exec_count = parent_exec;
            let p = Process::new(ProcessInit {
                id,
                pidns: Arc::clone(pidns),
                creds: Arc::clone(&creds),
                state,
                mm: mm_part,
            });
            p.set_parent_id(parent.id());
            signals::share_actions(
                &ctx.process,
                &p,
                f & CLONE_SIGHAND != 0,
                f & CLONE_CLEAR_SIGHAND != 0,
            );
            p
        }
    };
    // The thread, with the namespaces the clone made or its creator's.
    let fs_part = ctx
        .thread
        .fs
        .for_clone(f & CLONE_FILES != 0, f & CLONE_FS != 0);
    if let Some(context) = &made.context {
        drop(fs_part.context.replace(Arc::clone(context)));
    }
    // A clone that shares the address map but not the table: the parent's slots go, since the
    // child's numbers mean other files in the same space. A thread's leaves both tables naming
    // nothing until an exec; any other keeps every table of the map from naming while the child
    // holds the map.
    if f & CLONE_VM != 0 && f & CLONE_FILES == 0 {
        let parent_table = ctx.thread.fs.files.get();
        if thread_clone {
            parent_table.clear_slots(true);
            fs_part.files.get().clear_slots(true);
        } else {
            let any: Arc<dyn std::any::Any + Send + Sync> = parent_map.clone();
            parent_table.map_shared(Arc::downgrade(&any));
        }
    }
    let thread = Thread::new(ThreadInit {
        id,
        process: Arc::downgrade(&process),
        start_ns,
        creds: Arc::clone(&creds),
        fs: fs_part,
    });
    ns::give_thread(&kernel, &ctx.thread, &thread, made);
    // Every new thread takes its maker's name.
    *thread.proc.name.lock() = *ctx.thread.proc.name.lock();
    // The space is the child's from its making, so a reader of its memory (`process_vm_readv`,
    // `/proc/<pid>/mem`) finds it before the child first runs.
    drop(thread.set_space(Some(Arc::clone(&space))));
    if thread_clone {
        // A new thread of the same process shares the caller's credential ID.
        thread.creds.adopt_id(&ctx.thread.creds);
    }
    signals::clone_thread(&ctx.thread, &thread, f);
    inherit(ctx, &thread);
    if f & CLONE_CHILD_CLEARTID != 0 {
        thread
            .futex
            .clear_child_tid
            .store(args.child_tid, Ordering::Release);
    }
    let vfork = (f & CLONE_VFORK != 0).then(|| Arc::new(VforkDone::new(Arc::clone(&ctx.thread))));
    if let Some(v) = &vfork {
        *thread.proc.vfork.lock() = Some(Arc::clone(v));
    }
    // The registers: `rax` 0, the stack and the TLS when given.
    let mut regs: Regs = ctx.regs;
    regs.rax = 0;
    if args.stack != 0 {
        regs.rsp = args.stack;
    }
    if f & CLONE_SETTLS != 0 {
        regs.fsbase = args.tls;
    }
    let local = pidns.local_id(id).unwrap_or(id);
    let caller_local = ctx.process.pidns().local_id(id).unwrap_or(0);
    // Into the table; the creator's process takes the child. A new thread joins a group stop
    // in progress.
    {
        let mut s = process.state.lock();
        if thread_clone && s.signals.stopped() {
            thread.stop_pending.store(true, Ordering::SeqCst);
        }
        if thread_clone {
            // A filter sync since the inherit holds this lock: it reaches the new thread here.
            super::filter::join(&ctx.thread, &thread);
        }
        s.threads.push(Arc::clone(&thread));
    }
    {
        let mut t = kernel.table.lock();
        if pidns.init_ended() {
            drop(t);
            process
                .state
                .lock()
                .threads
                .retain(|x| !Arc::ptr_eq(x, &thread));
            return Err(Errno::ENOMEM);
        }
        if !thread_clone {
            t.insert_process(Arc::clone(&process));
        }
        t.insert_thread(Arc::clone(&thread));
    }
    if !thread_clone {
        let parent = process.state.lock().parent.upgrade();
        if let Some(p) = parent {
            p.state.lock().children.push(Arc::clone(&process));
        }
    }
    kernel.stats.threads_started.fetch_add(1, Ordering::Relaxed);
    if !thread_clone {
        kernel
            .stats
            .processes_started
            .fetch_add(1, Ordering::Relaxed);
    }
    // A clone that passes the deferred limit gives the caller's mark to the child.
    if ctx.thread.proc.nproc_exceeded.swap(false, Ordering::AcqRel) {
        thread.proc.nproc_exceeded.store(true, Ordering::Release);
    }
    // 18. A caller that is ending takes the clone back.
    if ctx.thread.interrupted() && ctx.process.state.lock().exiting.is_some() {
        take_back(&kernel, &process, &thread, thread_clone);
        return Err(Errno::EINTR);
    }
    // The TID words: faults are ignored.
    if f & CLONE_CHILD_SETTID != 0 {
        let _ = space.write(args.child_tid, &local.to_le_bytes());
    }
    if f & CLONE_PARENT_SETTID != 0 {
        let _ = ctx
            .space
            .write(args.parent_tid, &caller_local.to_le_bytes());
    }
    // 19. The pidfd, at the parent-TID word of the legacy call or clone3's own.
    if f & CLONE_PIDFD != 0
        && let Err(e) = give_pidfd(ctx, &process, args)
    {
        take_back(&kernel, &process, &thread, thread_clone);
        return Err(e);
    }
    let event = ptrace::clone_child(ctx, &thread, f, args.exit_signal as u32);
    if !thread_clone {
        let cpu = process.state.lock().rlimits.get(RLIMIT_CPU).soft;
        if cpu != RLIM_INFINITY {
            time::watch_cpu(&kernel, &process);
        }
    }
    // The FPU state the child starts with.
    let fpu = host
        .fpu_size()
        .ok()
        .map(|n| {
            let mut buf = vec![0u8; n];
            host.fpu_get(&mut buf).map(|()| buf)
        })
        .and_then(Result::ok);
    // 19. The start.
    let job = {
        let kernel = Arc::clone(&kernel);
        let thread = Arc::clone(&thread);
        let process = Arc::clone(&process);
        let space = Arc::clone(&space);
        move |_fresh: bool| start(kernel, thread, process, space, regs, fpu)
    };
    if let Err(e) = host.spawn_tenant(Box::new(job)) {
        take_back(&kernel, &process, &thread, thread_clone);
        return Err(e);
    }
    if event != 0 {
        ptrace::event(ctx, event, u64::from(caller_local as u32));
    }
    if let Some(v) = vfork {
        wait_vfork(ctx, &v);
        // The child released its parent: the `VFORK_DONE` event, where the tracer asked it.
        if v.done() {
            ptrace::event(
                ctx,
                crate::ptrace::PTRACE_EVENT_VFORK_DONE,
                u64::from(caller_local as u32),
            );
        }
    }
    Ok(u64::from(caller_local as u32))
}

/// A pidfd of the new process in the caller's table, its number written at the pidfd word; a
/// failed write takes the number back.
fn give_pidfd(ctx: &mut ThreadContext, process: &Arc<Process>, args: &CloneArgs) -> SysResult<()> {
    let file = super::pidfd::make(
        ctx,
        signals::PidfdTarget::Process(Arc::clone(process)),
        false,
    )?;
    let n = crate::fs::fd::install(ctx, Arc::clone(&file), 0, true)?;
    if ctx.space.write(args.pidfd, &n.to_le_bytes()).is_err() {
        crate::io::file::take_back(ctx, n, &file);
        return Err(Errno::EFAULT);
    }
    Ok(())
}

/// What a new task copies of its creator beside the signals: scheduling with reset-on-fork
/// applied, the NUMA policy, the session keyring, the timer slack (as both slack and default), the
/// seccomp mode and filters, `no_new_privs` (in the credentials).
fn inherit(ctx: &ThreadContext, thread: &Thread) {
    let mut sched = ctx.thread.sched.load(Ordering::Relaxed);
    if sched & (1 << 24) != 0 {
        // Real-time and deadline become normal, a negative nice 0, and the child does not
        // reset again.
        sched &= !(0xffff | (1 << 24));
        let nice = ((sched >> 16) & 0xff) as u8 as i8;
        if nice < 0 {
            sched &= !(0xff << 16);
        }
    }
    thread.sched.store(sched, Ordering::Relaxed);
    thread.mm.policy.store(
        ctx.thread.mm.policy.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
    let keyring = ctx.thread.proc.keys.session.lock().clone();
    drop(thread.proc.keys.session.swap(keyring));
    let slack = ctx.thread.timer_slack();
    thread.slack.store(slack, Ordering::Relaxed);
    thread.slack_default.store(slack, Ordering::Relaxed);
    let filter = ctx.thread.proc.filter.lock().clone();
    *thread.proc.filter.lock() = filter;
    let (a, fl, w) = ctx.thread.filter_allows();
    thread.set_work(ctx.thread.work() & WORK_SECCOMP_MASK, a, fl, w);
}

/// Takes back a task that never ran.
fn take_back(kernel: &Kernel, process: &Arc<Process>, thread: &Arc<Thread>, thread_clone: bool) {
    thread.set_alive(false);
    process
        .state
        .lock()
        .threads
        .retain(|t| !Arc::ptr_eq(t, thread));
    {
        let mut t = kernel.table.lock();
        drop(t.remove_thread(thread.id()));
        if !thread_clone {
            drop(t.remove_process(process.id()));
        }
    }
    if !thread_clone {
        let parent = process.state.lock().parent.upgrade();
        if let Some(p) = parent {
            p.state.lock().children.retain(|c| !Arc::ptr_eq(c, process));
        }
    }
}

/// The new task's job on its sentry thread: its FPU state, then the run loop.
fn start(
    kernel: Arc<Kernel>,
    thread: Arc<Thread>,
    process: Arc<Process>,
    space: Arc<dyn Space>,
    regs: Regs,
    fpu: Option<Vec<u8>>,
) {
    let host = Arc::clone(kernel.host());
    thread.set_host_tid(host.gettid());
    super::sched::start_thread(&*host, &thread);
    let mut ctx = ThreadContext::new(kernel, Arc::clone(&thread), process, space);
    ctx.regs = regs;
    if host.fpu_set(fpu.as_deref()).is_err() {
        // The sentry thread may have served another task, whose state it still holds.
        let _ = host.fpu_set(None);
    }
    run(&mut ctx);
    thread.old_space.let_go();
    thread.set_host_tid(0);
}

/// A `vfork` parent waits until the child execs or ends; only `SIGKILL`, the process's end or
/// another thread's exec end the wait. Any other signal waits for its end: the interrupt is
/// taken and given back after the wait.
fn wait_vfork(ctx: &ThreadContext, v: &Arc<VforkDone>) {
    let host = Arc::clone(ctx.kernel.host());
    let mut took = false;
    loop {
        let got = ctx
            .thread
            .block_until(&host, None, Watch::Park, |_| v.done().then_some(()));
        match got {
            Ok(()) => break,
            Err(WaitEnd::Interrupted) => {
                let ends = {
                    let s = ctx.process.state.lock();
                    s.exiting.is_some() || s.exec_tid != 0
                };
                if ends || signals::pending_for(&ctx.thread, &ctx.process, signals::SIGKILL) {
                    break;
                }
                took |= ctx.thread.take_interrupt();
            }
            Err(_) => {}
        }
    }
    if took {
        ctx.thread.interrupted.store(true, Ordering::SeqCst);
    }
}
