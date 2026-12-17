//! Signals: actions, masks, delivery, frames and restarts, sending, stops, the watcher.
//!
//! **Owner: step S6 (signals, time, futexes, ptrace).** This module plugs in at:
//!
//! - [`register`], for the signal calls (`rt_sigaction`, `rt_sigprocmask`, `rt_sigpending`,
//!   `rt_sigtimedwait`, `rt_sigsuspend`, `pause`, `sigaltstack`, `rt_sigreturn`,
//!   `restart_syscall`, `kill`, `tkill`, `tgkill`, `rt_sigqueueinfo`, `rt_tgsigqueueinfo`,
//!   `pidfd_send_signal`);
//! - [`deliver`], step 2 of the run loop, after the core took the interrupted flag;
//! - [`force_fault`], the exit handler's answer to a fault exit and to a refused enter;
//! - [`HostSignals`], its part of the host (the watcher, guest timers, clocks past the core's);
//! - its parts of the state objects: [`KernelPart`] (`kernel.signals`: the watcher, "a process
//!   stopped"), [`ProcessPart`] (`process.signals`: the pending set, the action slot, the child
//!   waiters), [`StatePart`] (`state.signals`: the stop under the state lock), [`ThreadPart`]
//!   (`thread.signals`: masks, pending set, alternate stack), [`ContextPart`] (`ctx.signals`: the
//!   saved mask, the restart block, the signal the thread forced on itself);
//! - the hooks other subsystems call: [`send_process`], [`send_thread`] (the sentry's own sends),
//!   [`notify_parent`], [`clone_thread`], [`share_actions`], [`exec_reset`], [`stop_check`] (a
//!   thread that ended counts for a stop), [`set_saved_mask`], [`set_restart`].

mod action;
mod calls;
mod deliver;
mod frame;
mod info;
mod send;
mod signalfd;
mod watcher;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

pub use action::{
    ActionSlot, Actions, SA_EXPOSE_TAGBITS, SA_KNOWN, SA_NOCLDSTOP, SA_NOCLDWAIT, SA_NODEFER,
    SA_ONSTACK, SA_RESETHAND, SA_RESTART, SA_RESTORER, SA_SIGINFO, SIG_DFL, SIG_IGN, SigAction,
    UNBLOCKABLE, action_of, new_actions,
};
pub(crate) use calls::{ns_of, read_itimerspec, read_timespec};
#[cfg(test)]
pub(crate) use deliver::apply_restart;
pub use deliver::{deliver, force_fault, force_signal, stop_check, wait_stopped};
pub use frame::{
    AltStack, FRAME_FIXED, MINSIGSTKSZ, SS_AUTODISARM, SS_DISABLE, SS_ONSTACK, on_stack, settle_fpu,
};
pub use info::{
    AUDIT_ARCH_X86_64, CLD_CONTINUED, CLD_DUMPED, CLD_EXITED, CLD_KILLED, CLD_STOPPED, CLD_TRAPPED,
    MARK_FORCED, MARK_FORCED_BLOCKED, MARK_QUEUED, MARK_TIMER, MARK_TRACED, SI_KERNEL, SI_MESGQ,
    SI_QUEUE, SI_SIGIO, SI_TIMER, SI_TKILL, SI_USER, SIGINFO_SIZE, SYS_SECCOMP, SigInfo,
};
pub use send::{
    PidfdTarget, is_ns_init, may_signal, notify_parent, queue_process, queue_thread, send_process,
    send_thread, send_to_pidfd, sender_in_ancestor,
};
pub use signalfd::{SFD_CLOEXEC, SFD_NONBLOCK, SignalFd};
pub use watcher::{AsyncEvent, IoHandler, Watcher};

use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::platform::{Errno, Host, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::pending::{Pending, bit};
use crate::task::thread::WORK_TRACE_MASK;
use crate::task::{Process, Thread};

pub const SIGHUP: u32 = 1;
pub const SIGINT: u32 = 2;
pub const SIGQUIT: u32 = 3;
pub const SIGILL: u32 = 4;
pub const SIGTRAP: u32 = 5;
pub const SIGABRT: u32 = 6;
pub const SIGBUS: u32 = 7;
pub const SIGFPE: u32 = 8;
pub const SIGKILL: u32 = 9;
pub const SIGUSR1: u32 = 10;
pub const SIGSEGV: u32 = 11;
pub const SIGUSR2: u32 = 12;
pub const SIGPIPE: u32 = 13;
pub const SIGALRM: u32 = 14;
pub const SIGTERM: u32 = 15;
pub const SIGSTKFLT: u32 = 16;
pub const SIGCHLD: u32 = 17;
pub const SIGCONT: u32 = 18;
pub const SIGSTOP: u32 = 19;
pub const SIGTSTP: u32 = 20;
pub const SIGTTIN: u32 = 21;
pub const SIGTTOU: u32 = 22;
pub const SIGURG: u32 = 23;
pub const SIGXCPU: u32 = 24;
pub const SIGXFSZ: u32 = 25;
pub const SIGVTALRM: u32 = 26;
pub const SIGPROF: u32 = 27;
pub const SIGWINCH: u32 = 28;
pub const SIGIO: u32 = 29;
pub const SIGPWR: u32 = 30;
pub const SIGSYS: u32 = 31;

/// The stop signals.
pub const STOP_SIGNALS: u64 = bit(SIGSTOP) | bit(SIGTSTP) | bit(SIGTTIN) | bit(SIGTTOU);

/// What a signal does with no handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultAction {
    Terminate,
    Core,
    Ignore,
    Stop,
    Continue,
}

/// The default action of `signo`.
pub const fn default_action(signo: u32) -> DefaultAction {
    match signo {
        SIGCHLD | SIGURG | SIGWINCH => DefaultAction::Ignore,
        SIGCONT => DefaultAction::Continue,
        SIGSTOP | SIGTSTP | SIGTTIN | SIGTTOU => DefaultAction::Stop,
        SIGQUIT | SIGILL | SIGTRAP | SIGABRT | SIGBUS | SIGFPE | SIGSEGV | SIGXCPU | SIGXFSZ
        | SIGSYS => DefaultAction::Core,
        _ => DefaultAction::Terminate,
    }
}

/// One event of the asynchronous watcher's signalfd, as the host hands it over.
pub type HostEvents = Vec<AsyncEvent>;

/// The signals' part of the host: the asynchronous event watcher, guest timers that signal it,
/// and the clocks past the core's.
pub trait HostSignals {
    /// Prepares the watcher: blocks its signals in the calling thread's process and makes its
    /// signalfd. Called once, before the watcher thread starts.
    fn async_prepare(&self) -> SysResult<()>;

    /// Waits up to `timeout_ns` (`None`: no bound) for an event of the watcher; answers whether
    /// one waits.
    fn async_poll(&self, timeout_ns: Option<u64>) -> SysResult<bool>;

    /// Takes every event that waits.
    fn async_take(&self, out: &mut HostEvents) -> SysResult<()>;

    /// Arms (or disarms) a real descriptor with the watcher: `F_SETOWN_EX` naming the sentry's
    /// process, `F_SETSIG` 62 and `O_ASYNC`. A host that cannot answers `ENOSYS`: the tenant's
    /// `F_SETFL` then fails, as no flag may be set that sends nothing.
    fn async_arm(&self, _fd: i32, _on: bool) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// A guest timer on `clock` that signals the watcher with `key` (signal 61,
    /// `SIGEV_THREAD_ID`); answers its ID.
    fn timer_create(&self, clock: i32, key: u64) -> SysResult<i32>;

    /// Sets a guest timer: `new` is `struct itimerspec` (interval seconds, interval nanoseconds,
    /// value seconds, value nanoseconds); answers the old setting.
    fn timer_settime(&self, id: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]>;

    /// A guest timer's setting.
    fn timer_gettime(&self, id: i32) -> SysResult<[i64; 4]>;

    /// Deletes a guest timer.
    fn timer_delete(&self, id: i32);

    /// A clock's resolution.
    fn clock_getres(&self, clock: i32) -> SysResult<(i64, i64)>;

    /// `adjtimex` with the sentry's own copy of the 208-byte record; answers the clock state.
    fn adjtimex(&self, record: &mut [u8; 208]) -> SysResult<i32>;

    /// A timerfd's setting, as `timerfd_settime` takes it.
    fn timerfd_gettime(&self, fd: i32) -> SysResult<[i64; 4]>;
}

/// The sentry-wide part, `kernel.signals`.
#[derive(Debug, Default)]
pub struct KernelPart {
    /// The asynchronous event watcher.
    pub watcher: Watcher,
    /// Set at the first stop of any process; the orphan rule reads it.
    pub any_stopped: AtomicBool,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }
}

/// The threads that wait for a change of a process's children or tracees (`wait4`, `waitid`).
#[derive(Debug)]
pub struct Waiters {
    list: Lock<Vec<Arc<Thread>>>,
}

impl Default for Waiters {
    fn default() -> Waiters {
        Waiters {
            list: Lock::with_class(Vec::new(), "signals::Waiters"),
        }
    }
}

impl Waiters {
    /// Registers a thread before it looks at its children; it wakes at any change.
    #[track_caller]
    pub fn add(&self, thread: &Arc<Thread>) {
        self.list.lock().push(Arc::clone(thread));
    }

    /// Takes a thread off after its wait.
    #[track_caller]
    pub fn remove(&self, thread: &Arc<Thread>) {
        let mut l = self.list.lock();
        if let Some(i) = l.iter().position(|t| Arc::ptr_eq(t, thread)) {
            l.swap_remove(i);
        }
    }

    /// Wakes every waiter; the list is cloned first.
    #[track_caller]
    pub fn wake(&self, host: &dyn Host) {
        let l = self.list.lock().clone();
        for t in l {
            t.wake(host);
        }
    }

    #[track_caller]
    pub fn len(&self) -> usize {
        self.list.lock().len()
    }

    #[track_caller]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The process's part, `process.signals`.
#[derive(Debug)]
pub struct ProcessPart {
    /// Signals for the process.
    pub pending: Pending,
    /// The actions, behind the sharing slot of `CLONE_SIGHAND`.
    pub actions: ActionSlot,
    /// Threads that wait for a change of this process's children or tracees.
    pub waiters: Waiters,
    /// The signalfds the process made, whose mirrors a send sets.
    pub signalfds: Lock<Vec<Weak<SignalFd>>>,
    /// Raised by every `SIGCONT` and `SIGKILL`, only under the state lock; read with no lock by
    /// a delivery that takes no state lock, and again inside a hold of it.
    pub continue_seq: AtomicU64,
}

impl Default for ProcessPart {
    fn default() -> ProcessPart {
        ProcessPart {
            pending: Pending::new(),
            actions: new_actions(),
            waiters: Waiters::default(),
            signalfds: Lock::with_class(Vec::new(), "signals::signalfds"),
            continue_seq: AtomicU64::new(0),
        }
    }
}

/// A process's stop state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    #[default]
    Running,
    /// A group stop by `signo` waits for the threads that have "stop pending".
    Stopping {
        signo: u32,
    },
    Stopped {
        signo: u32,
    },
    Continued,
}

/// A change of a process that its parent's wait has not reported yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReport {
    Stopped(u32),
    Continued,
}

/// The part under the process's state lock, `state.signals`.
#[derive(Debug, Default)]
pub struct StatePart {
    pub stop: Stop,
    /// The stop or continue the parent's `WUNTRACED` or `WCONTINUED` wait has not taken.
    pub report: Option<WaitReport>,
}

impl StatePart {
    /// Whether a stop holds the process (stopping or stopped, not running, not continued).
    pub fn stopped(&self) -> bool {
        matches!(self.stop, Stop::Stopping { .. } | Stop::Stopped { .. })
    }

    /// The signal of the stop that holds the process.
    pub fn stop_signal(&self) -> Option<u32> {
        match self.stop {
            Stop::Stopping { signo } | Stop::Stopped { signo } => Some(signo),
            _ => None,
        }
    }
}

/// The thread's part, `thread.signals`.
#[derive(Debug)]
pub struct ThreadPart {
    /// Signals for the thread.
    pub pending: Pending,
    /// Blocked signals.
    pub blocked: AtomicU64,
    /// The signals of an `rt_sigtimedwait` in progress.
    pub waitmask: AtomicU64,
    /// The alternate stack.
    pub altstack: Lock<AltStack>,
}

impl Default for ThreadPart {
    fn default() -> ThreadPart {
        ThreadPart {
            pending: Pending::new(),
            blocked: AtomicU64::new(0),
            waitmask: AtomicU64::new(0),
            altstack: Lock::new(AltStack::default()),
        }
    }
}

/// A call's restart block: what `restart_syscall` resumes. A subsystem whose wait restarts
/// through the block sets it with its own resume function and up to six words.
#[derive(Clone, Copy, Debug)]
pub struct RestartBlock {
    pub resume: fn(&mut ThreadContext, [u64; 6]) -> SysResult<u64>,
    pub args: [u64; 6],
}

/// The context's part, `ctx.signals`.
#[derive(Debug, Default)]
pub struct ContextPart {
    /// The mask a call saved (`rt_sigsuspend`, `ppoll`, `pselect6`, `epoll_pwait`, ...): a
    /// handler's frame records it, and it is restored when no handler runs.
    pub saved_mask: Option<u64>,
    /// The restart block of the last call that answered `ERESTART_RESTARTBLOCK`.
    pub restart: Option<RestartBlock>,
    /// A signal the thread forced on itself (a fault, a seccomp trap), taken before either
    /// queue: the fault path takes no queue lock. A second forced signal goes to the queue.
    pub forced: Option<SigInfo>,
}

/// Registers the signal calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::RT_SIGACTION, action::rt_sigaction);
    table.handle(nr::RT_SIGPROCMASK, calls::rt_sigprocmask);
    table.handle(nr::RT_SIGRETURN, frame::rt_sigreturn);
    table.handle(nr::RT_SIGPENDING, calls::rt_sigpending);
    table.handle(nr::RT_SIGTIMEDWAIT, calls::rt_sigtimedwait);
    table.handle(nr::RT_SIGSUSPEND, calls::rt_sigsuspend);
    table.handle(nr::PAUSE, calls::pause);
    table.handle(nr::SIGALTSTACK, frame::sigaltstack);
    table.handle(nr::RESTART_SYSCALL, calls::restart_syscall);
    table.handle(nr::KILL, send::kill);
    table.handle(nr::TKILL, send::tkill);
    table.handle(nr::TGKILL, send::tgkill);
    table.handle(nr::RT_SIGQUEUEINFO, send::rt_sigqueueinfo);
    table.handle(nr::RT_TGSIGQUEUEINFO, send::rt_tgsigqueueinfo);
    table.handle(nr::PIDFD_SEND_SIGNAL, send::pidfd_send_signal);
    table.handle(nr::SIGNALFD, signalfd::signalfd);
    table.handle(nr::SIGNALFD4, signalfd::signalfd4);
}

/// Reads all of `buf` at `addr`: the switcher's copy first, then the space; a failure answers
/// `EFAULT`.
pub(crate) fn read_bytes(ctx: &ThreadContext, addr: u64, buf: &mut [u8]) -> SysResult<()> {
    if ctx.space.copied_bytes(addr, buf) {
        return Ok(());
    }
    ctx.space.read(addr, buf).map_err(|_| Errno::EFAULT)
}

/// Reads a `u64` at `addr`.
pub(crate) fn read_u64(ctx: &ThreadContext, addr: u64) -> SysResult<u64> {
    let mut b = [0u8; 8];
    read_bytes(ctx, addr, &mut b)?;
    Ok(u64::from_ne_bytes(b))
}

/// Writes a call's result as its last step: at the thread's return when the space can defer it
/// and the thread is not traced (its tracer reads the result at the exit stop), else now.
pub(crate) fn write_out(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if ctx.thread.work() & WORK_TRACE_MASK == 0 && ctx.space.defer_write(addr, bytes) {
        return Ok(());
    }
    ctx.space.write(addr, bytes).map_err(|_| Errno::EFAULT)
}

/// Drops the signals of `mask` from the process's queue and every thread's.
pub fn discard_everywhere(process: &Process, mask: u64) {
    process.signals.pending.discard(mask);
    for t in process.threads() {
        t.signals.pending.discard(mask);
    }
}

/// Whether the thread may take a signal now: its own or its process's pending set holds one
/// outside its blocked mask.
pub fn takeable(thread: &Thread, process: &Process) -> bool {
    let blocked = thread.signals.blocked.load(Ordering::SeqCst) & !UNBLOCKABLE;
    (thread.signals.pending.set() | process.signals.pending.set()) & !blocked != 0
}

/// Whether `signo` is pending for the thread or its process.
pub fn pending_for(thread: &Thread, process: &Process, signo: u32) -> bool {
    thread.signals.pending.has(signo) || process.signals.pending.has(signo)
}

/// Saves the thread's mask for the frame or the end of the call, and blocks `mask` for the call
/// (`ppoll`, `pselect6`, `epoll_pwait`).
pub fn set_saved_mask(ctx: &mut ThreadContext, mask: u64) {
    let old = ctx
        .thread
        .signals
        .blocked
        .swap(mask & !UNBLOCKABLE, Ordering::SeqCst);
    if ctx.signals.saved_mask.is_none() {
        ctx.signals.saved_mask = Some(old);
    }
}

/// Puts the saved mask back now: the end of a masked wait that a signal did not interrupt.
pub fn restore_saved_mask(ctx: &mut ThreadContext) {
    if let Some(mask) = ctx.signals.saved_mask.take() {
        ctx.thread
            .signals
            .blocked
            .store(mask & !UNBLOCKABLE, Ordering::SeqCst);
    }
}

/// Sets the restart block of a call that answers `ERESTART_RESTARTBLOCK` (a sleep, a futex wait,
/// a `poll`).
pub fn set_restart(
    ctx: &mut ThreadContext,
    resume: fn(&mut ThreadContext, [u64; 6]) -> SysResult<u64>,
    args: [u64; 6],
) {
    ctx.signals.restart = Some(RestartBlock { resume, args });
}

/// A clone's copy of the thread's signal state: the blocked mask, and the alternate stack unless
/// the flags are `CLONE_VM` without `CLONE_VFORK`.
pub fn clone_thread(parent: &Thread, child: &Thread, flags: u64) {
    const CLONE_VM: u64 = 0x100;
    const CLONE_VFORK: u64 = 0x4000;
    child.signals.blocked.store(
        parent.signals.blocked.load(Ordering::SeqCst),
        Ordering::SeqCst,
    );
    if flags & CLONE_VM == 0 || flags & CLONE_VFORK != 0 {
        let stack = *parent.signals.altstack.lock();
        *child.signals.altstack.lock() = stack;
    }
}

/// `CLONE_SIGHAND`: the child shares the parent's actions; otherwise it takes a copy.
/// `CLONE_CLEAR_SIGHAND` resets every handled action of the copy to the default.
pub fn share_actions(parent: &Process, child: &Process, share: bool, clear: bool) {
    let table = parent.signals.actions.get();
    if share {
        drop(child.signals.actions.replace(table));
        return;
    }
    let mut copy = table.lock().clone();
    if clear {
        for a in copy.0.iter_mut() {
            if a.handles() {
                *a = SigAction::default();
            }
        }
    }
    drop(child.signals.actions.replace(Arc::new(Lock::new(copy))));
}

/// An exec: the process takes a private copy of its actions and resets it; the alternate stack
/// is disabled; the blocked mask and pending signals stay.
pub fn exec_reset(process: &Process, thread: &Thread) {
    let table = process.signals.actions.get();
    let mut copy = table.lock().clone();
    copy.reset_for_exec();
    drop(process.signals.actions.replace(Arc::new(Lock::new(copy))));
    *thread.signals.altstack.lock() = AltStack::default();
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
