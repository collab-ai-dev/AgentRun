//! Ptrace between the sentry's own processes: attach and seize, stops, the syscall stops, the
//! exit event, `PTRACE_SYSEMU`, peeks and pokes, and `process_vm_readv` and `process_vm_writev`.
//!
//! **Owner: step S6 (signals, time, futexes, ptrace).** It plugs in at [`register`] (`ptrace`,
//! `process_vm_readv`, `process_vm_writev`), the serve's hooks [`syscall_entry`] and
//! [`syscall_exit`], the run loop's [`exit_event`], delivery's [`signal_stop`],
//! [`group_stop`] and [`interrupt_stop`], and its parts of the state objects (`process.ptrace`:
//! the tracee list; `thread.ptrace`: the trace, "traces released"). The hooks other subsystems
//! call: [`event`] (a clone's, an exec's or a vfork's event stop), [`clone_child`] (the trace of
//! a new child), [`exec_traced`] (an exec's event or `SIGTRAP`), [`release_tracer`] (a tracer's
//! end) and [`wait_tracees`] (a tracer's `wait4` and `waitid`).

mod requests;
mod stop;
mod vm;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

pub use stop::{
    TraceeReport, clone_child, event, exec_traced, exit_event, forget_reaped, group_stop,
    interrupt_stop, release_tracer, signal_stop, syscall_entry, syscall_exit, wait_tracees,
};

use crate::lock::Lock;
use crate::platform::{Host, Regs, SysResult};
use crate::signals::SigInfo;
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_PTRACE;
use crate::task::{Credentials, Process, Thread};

pub const PTRACE_TRACEME: u64 = 0;
pub const PTRACE_PEEKTEXT: u64 = 1;
pub const PTRACE_PEEKDATA: u64 = 2;
pub const PTRACE_PEEKUSR: u64 = 3;
pub const PTRACE_POKETEXT: u64 = 4;
pub const PTRACE_POKEDATA: u64 = 5;
pub const PTRACE_POKEUSR: u64 = 6;
pub const PTRACE_CONT: u64 = 7;
pub const PTRACE_KILL: u64 = 8;
pub const PTRACE_SINGLESTEP: u64 = 9;
pub const PTRACE_GETREGS: u64 = 12;
pub const PTRACE_SETREGS: u64 = 13;
pub const PTRACE_GETFPREGS: u64 = 14;
pub const PTRACE_SETFPREGS: u64 = 15;
pub const PTRACE_ATTACH: u64 = 16;
pub const PTRACE_DETACH: u64 = 17;
pub const PTRACE_SYSCALL: u64 = 24;
pub const PTRACE_ARCH_PRCTL: u64 = 30;
pub const PTRACE_SYSEMU: u64 = 31;
pub const PTRACE_SYSEMU_SINGLESTEP: u64 = 32;
pub const PTRACE_SETOPTIONS: u64 = 0x4200;
pub const PTRACE_GETEVENTMSG: u64 = 0x4201;
pub const PTRACE_GETSIGINFO: u64 = 0x4202;
pub const PTRACE_SETSIGINFO: u64 = 0x4203;
pub const PTRACE_GETREGSET: u64 = 0x4204;
pub const PTRACE_SETREGSET: u64 = 0x4205;
pub const PTRACE_SEIZE: u64 = 0x4206;
pub const PTRACE_INTERRUPT: u64 = 0x4207;
pub const PTRACE_LISTEN: u64 = 0x4208;
pub const PTRACE_GETSIGMASK: u64 = 0x420a;
pub const PTRACE_SETSIGMASK: u64 = 0x420b;
pub const PTRACE_GET_SYSCALL_INFO: u64 = 0x420e;

pub const PTRACE_O_TRACESYSGOOD: u32 = 1;
pub const PTRACE_O_TRACEFORK: u32 = 2;
pub const PTRACE_O_TRACEVFORK: u32 = 4;
pub const PTRACE_O_TRACECLONE: u32 = 8;
pub const PTRACE_O_TRACEEXEC: u32 = 0x10;
pub const PTRACE_O_TRACEVFORKDONE: u32 = 0x20;
pub const PTRACE_O_TRACEEXIT: u32 = 0x40;
pub const PTRACE_O_TRACESECCOMP: u32 = 0x80;
pub const PTRACE_O_EXITKILL: u32 = 0x10_0000;
/// Every option a tracer may set.
pub const PTRACE_O_MASK: u32 = 0x10_00ff;

pub const PTRACE_EVENT_FORK: u32 = 1;
pub const PTRACE_EVENT_VFORK: u32 = 2;
pub const PTRACE_EVENT_CLONE: u32 = 3;
pub const PTRACE_EVENT_EXEC: u32 = 4;
pub const PTRACE_EVENT_VFORK_DONE: u32 = 5;
pub const PTRACE_EVENT_EXIT: u32 = 6;
pub const PTRACE_EVENT_SECCOMP: u32 = 7;
pub const PTRACE_EVENT_STOP: u32 = 128;

/// The kind of a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopKind {
    Signal,
    Group,
    SyscallEntry,
    SyscallExit,
    Event(u32),
    Interrupt,
}

/// What the tracer asked at a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    /// Run on, delivering `signo` (0: none).
    Run { signo: u32 },
    /// Leave the trace, delivering `signo`.
    Detach { signo: u32 },
    /// Stay in the group stop, listening.
    Listen,
}

/// The tracee's state at a stop, which the tracer reads and changes.
#[derive(Clone, Debug)]
pub struct StopState {
    pub kind: StopKind,
    /// The wait status's code: the status is `0x7f | code << 8`.
    pub code: i32,
    pub info: Option<SigInfo>,
    pub regs: Regs,
    pub orig_rax: u64,
    pub fpu: Vec<u8>,
    pub regs_changed: bool,
    pub fpu_changed: bool,
    /// A wait of the tracer reported it.
    pub reported: bool,
}

/// The state of a trace under its lock.
#[derive(Debug, Default)]
pub struct TraceState {
    pub options: u32,
    pub stop: Option<StopState>,
    pub resume: Option<Resume>,
    pub event_msg: u64,
    /// The continue sequence whose group stop was reported.
    pub group_seq: Option<u64>,
    pub listening: bool,
    /// The tracee's exit status, kept for the tracer's wait.
    pub exit_status: Option<i32>,
    /// The trace ended: a detach, or the tracer's end.
    pub ended: bool,
}

/// One trace: a tracee's link to its tracer.
#[derive(Debug)]
pub struct Trace {
    pub tracer: Weak<Thread>,
    pub tracer_process: Weak<Process>,
    pub seized: bool,
    /// The tracer's credentials when the trace began.
    pub creds: Arc<Credentials>,
    pub state: Lock<TraceState>,
}

impl Trace {
    pub fn new(
        tracer: &Arc<Thread>,
        tracer_process: &Arc<Process>,
        seized: bool,
        options: u32,
        creds: Arc<Credentials>,
    ) -> Arc<Trace> {
        Arc::new(Trace {
            tracer: Arc::downgrade(tracer),
            tracer_process: Arc::downgrade(tracer_process),
            seized,
            creds,
            state: Lock::with_class(
                TraceState {
                    options,
                    ..TraceState::default()
                },
                "ptrace::trace",
            ),
        })
    }

    /// Whether `thread` is the tracer.
    pub fn traced_by(&self, thread: &Arc<Thread>) -> bool {
        std::ptr::eq(self.tracer.as_ptr(), Arc::as_ptr(thread))
    }

    #[track_caller]
    pub fn options(&self) -> u32 {
        self.state.lock().options
    }
}

/// The sentry-wide part, `kernel.ptrace`.
#[derive(Debug, Default)]
pub struct KernelPart {}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }
}

/// The process's part, `process.ptrace`: the threads this process traces.
#[derive(Debug)]
pub struct ProcessPart {
    pub tracees: Lock<Vec<Arc<Thread>>>,
}

impl Default for ProcessPart {
    fn default() -> ProcessPart {
        ProcessPart {
            tracees: Lock::with_class(Vec::new(), "ptrace::tracees"),
        }
    }
}

/// The part under the process's state lock, `state.ptrace`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.ptrace`.
#[derive(Debug)]
pub struct ThreadPart {
    /// The trace that holds the thread.
    pub trace: Lock<Option<Arc<Trace>>>,
    /// Set at the tracer's end under its process's tracee list: no trace takes the thread as its
    /// tracer after.
    pub released: AtomicBool,
}

impl Default for ThreadPart {
    fn default() -> ThreadPart {
        ThreadPart {
            trace: Lock::with_class(None, "ptrace::slot"),
            released: AtomicBool::new(false),
        }
    }
}

impl ThreadPart {
    /// The trace, if one holds the thread.
    #[track_caller]
    pub fn get(&self) -> Option<Arc<Trace>> {
        self.trace.lock().clone()
    }

    pub fn released(&self) -> bool {
        self.released.load(Ordering::SeqCst)
    }
}

/// The context's part, `ctx.ptrace`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// Registers the trace calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::PTRACE, requests::ptrace);
    table.handle(nr::PROCESS_VM_READV, vm::process_vm_readv);
    table.handle(nr::PROCESS_VM_WRITEV, vm::process_vm_writev);
}

/// The attach right (and the read right with real IDs) of `caller` over a thread of `target`
/// with `theirs`: own process; else `CAP_SYS_PTRACE`, or the target's three uids equal the
/// caller's real uid and its three gids the caller's real gid; an undumpable target needs the
/// capability; finally the target's permitted set within the caller's, or the capability.
pub fn may_access(
    mine: &Credentials,
    caller: &Arc<Process>,
    theirs: &Credentials,
    target: &Arc<Process>,
) -> bool {
    if Arc::ptr_eq(caller, target) {
        return true;
    }
    let cap = mine.capable_over(&theirs.userns, CAP_SYS_PTRACE);
    let ids = theirs.ruid == mine.ruid
        && theirs.euid == mine.ruid
        && theirs.suid == mine.ruid
        && theirs.rgid == mine.rgid
        && theirs.egid == mine.rgid
        && theirs.sgid == mine.rgid;
    if !cap && !ids {
        return false;
    }
    // An undumpable image needs the capability over its memory's user namespace.
    {
        let s = target.state.lock();
        if !s.dumpable && !mine.capable_over(&s.mm_userns, CAP_SYS_PTRACE) {
            return false;
        }
    }
    cap || (crate::task::userns::same(&mine.userns, &theirs.userns)
        && theirs.caps.permitted & !mine.caps.permitted == 0)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
