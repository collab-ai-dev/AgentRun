//! Processes: clone, exit and wait, credentials, process groups and sessions, `prctl`, limits,
//! tenant seccomp filters, and the end of a thread and of a process.
//!
//! **Owner: step S4 (processes and memory, with `mm` and `exec`).** This module plugs in at:
//!
//! - [`register`], for the process calls (`clone`, `clone3`, `fork`, `vfork`, `exit`,
//!   `exit_group`, `wait4`, `waitid`, the ID and credential calls, the group and session calls,
//!   `prctl`, `arch_prctl`, `personality`, `set_tid_address`, the limit calls);
//! - the spawn's hooks: [`compile_filter`] (step 3) and [`install_filter`] (step 9);
//! - the serve's hook [`seccomp`] (step 3 of a call, while the work word has a mode);
//! - the ends: [`kill_process`], [`exit_group`], [`thread_end`] (step 7 of the run loop) and
//!   [`end_unstarted`] (a spawn whose job failed);
//! - the exec's: [`commit_creds`], [`release_vfork`], [`check_deferred_nproc`],
//!   [`take_leader_id`];
//! - its parts of the state objects: [`KernelPart`] (`kernel.proc`), [`ProcessPart`]
//!   (`process.proc`), [`StatePart`] (`state.proc`), [`ThreadPart`] (`thread.proc`),
//!   [`ContextPart`] (`ctx.proc`).
//!
//! - [`clone`]: `clone`, `clone3`, `fork`, `vfork` and the new task's run;
//! - [`exit`]: `exit`, `exit_group`, the end of a thread and of a process, re-parenting, reaping;
//! - [`in_place`]: the end in a thread's place, after a kill, a group exit or an exec;
//! - [`wait`]: `wait4`, `waitid`;
//! - [`ids`]: the ID calls, process groups and sessions;
//! - [`creds`]: the credential calls and the change of credentials;
//! - [`prctl`]: `prctl`, `arch_prctl`, `personality`;
//! - [`limits`]: `getrlimit`, `setrlimit`, `prlimit64`;
//! - [`pidfd`]: `pidfd_open`, `pidfd_getfd` and the notice a pidfd polls;
//! - [`ns`]: `unshare`, `setns`, UTS namespaces and their calls (`uname`, `sethostname`,
//!   `setdomainname`);
//! - [`filter`]: `seccomp`, strict mode and tenant filters, their sync and actions;
//! - [`bpf`]: classic BPF as a filter takes it: the checker, the interpreter, the abstract run.

pub mod bpf;
pub mod clone;
pub mod creds;
pub mod exit;
pub mod filter;
pub mod ids;
pub mod in_place;
pub mod info;
pub mod keys;
pub mod limits;
pub mod ns;
pub mod pidfd;
pub mod prctl;
pub mod sched;
pub mod userns;
pub mod wait;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use creds::commit_creds;
pub use exit::{end_unstarted, exit_group, kill_process, thread_end};
pub use filter::{Filter, compile_filter, install_filter, step as seccomp};
pub use in_place::end_in_place;

use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::platform::{Errno, Host, SysResult};
use crate::sys::CallTable;
use crate::task::Thread;
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_NPROC};

/// Registers the process calls.
pub(crate) fn register(table: &mut CallTable) {
    clone::register(table);
    exit::register(table);
    wait::register(table);
    ids::register(table);
    creds::register(table);
    prctl::register(table);
    limits::register(table);
    pidfd::register(table);
    ns::register(table);
    filter::register(table);
    sched::register(table);
    info::register(table);
    keys::register(table);
}

/// The sentry-wide part, `kernel.proc`.
#[derive(Debug, Default)]
pub struct KernelPart {
    /// The UTS namespaces processes made that live.
    pub uts_live: Arc<std::sync::atomic::AtomicUsize>,
    /// The kernel itself, set once at its making: a thread the end in a thread's place starts
    /// holds it.
    pub me: std::sync::OnceLock<std::sync::Weak<crate::kernel::Kernel>>,
    /// The keyrings and their users' quotas.
    pub keys: keys::Keys,
    /// The cgroup namespaces processes made that live.
    pub cgroup_live: Arc<std::sync::atomic::AtomicUsize>,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }
}

/// The process's part, `process.proc`.
#[derive(Debug, Default)]
pub struct ProcessPart {
    /// What the process's pidfds poll.
    pub pidfd: pidfd::PidfdNotice,
    /// The notice of the leader thread's `PIDFD_THREAD` pidfds, kept from the leader's end to
    /// the reap, when its ID goes.
    pub leader_pidfd: Lock<Option<Arc<pidfd::PidfdNotice>>>,
}

/// The part under the process's state lock, `state.proc`.
#[derive(Debug, Default)]
pub struct StatePart {
    /// The personality word.
    pub personality: u32,
    /// The process ran an exec since its start: its parent's `setpgid` answers `EACCES`.
    pub execed: bool,
    /// Where every thread called `exit`: the code of the last thread to begin its exit.
    pub exit_status: Option<crate::task::ExitStatus>,
}

/// What a `vfork` child owes the thread that made it.
#[derive(Debug)]
pub struct VforkDone {
    done: AtomicBool,
    waiter: Arc<Thread>,
}

impl VforkDone {
    pub fn new(waiter: Arc<Thread>) -> VforkDone {
        VforkDone {
            done: AtomicBool::new(false),
            waiter,
        }
    }

    pub fn done(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Releases the parent: the flag first, then the wake.
    pub fn release(&self, host: &dyn Host) {
        self.done.store(true, Ordering::SeqCst);
        self.waiter.wake(host);
    }
}

/// The thread's part, `thread.proc`.
#[derive(Debug, Default)]
pub struct ThreadPart {
    /// The tenant filters, newest first.
    pub filter: Lock<Option<Arc<Filter>>>,
    /// What this thread owes its `vfork` parent.
    pub vfork: Lock<Option<Arc<VforkDone>>>,
    /// A change of the real user left it over `RLIMIT_NPROC`: the next exec checks again.
    pub nproc_exceeded: AtomicBool,
    /// The thread began its `exit`; written under the state lock.
    pub exit_begun: AtomicBool,
    /// The thread's own `comm`, NUL-padded: a spawn names it, a clone and a fork give it the
    /// caller's, an exec the program's. All zero before it is first set (the process's then).
    pub name: Lock<[u8; 16]>,
    /// What the thread's `PIDFD_THREAD` pidfds poll.
    pub pidfd: Arc<pidfd::PidfdNotice>,
    /// The thread's UTS namespace; none is the first.
    pub uts: Lock<Option<Arc<ns::UtsNamespace>>>,
    /// The PID namespace of the thread's children that `unshare(CLONE_NEWPID)` or a `setns`
    /// set; none is its process's own.
    pub pidns_children: Lock<Option<Arc<crate::task::PidNamespace>>>,
    /// The thread's session keyring.
    pub keys: keys::ThreadKeys,
    /// The thread's cgroup namespace; none is the first.
    pub cgroup: Lock<Option<Arc<ns::CgroupNamespace>>>,
}

impl ThreadPart {
    /// Names the thread, a longer name cut to 15 bytes.
    pub fn set_name(&self, name: &[u8]) {
        let mut b = [0u8; 16];
        let n = name.len().min(15);
        b[..n].copy_from_slice(&name[..n]);
        *self.name.lock() = b;
    }
}

/// The context's part, `ctx.proc`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// Releases the thread's `vfork` parent, if it owes one.
pub fn release_vfork(ctx: &ThreadContext) {
    let owed = ctx.thread.proc.vfork.lock().take();
    if let Some(v) = owed {
        v.release(&**ctx.kernel.host());
    }
}

/// The tasks whose real user is `uid`.
fn tasks_of(ctx: &ThreadContext, uid: u32) -> u64 {
    let threads: Vec<Arc<Thread>> = ctx.kernel.table.lock().threads().cloned().collect();
    threads.iter().filter(|t| t.creds.get().ruid == uid).count() as u64
}

/// The deferred `RLIMIT_NPROC` of an exec: while the thread's mark is set and its real user
/// holds more tasks than the limit, `EAGAIN`; an exec under the limit clears the mark.
pub fn check_deferred_nproc(ctx: &ThreadContext) -> SysResult<()> {
    if !ctx.thread.proc.nproc_exceeded.load(Ordering::Acquire) {
        return Ok(());
    }
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_NPROC).soft;
    let uid = ctx.creds().ruid;
    if limit != RLIM_INFINITY && tasks_of(ctx, uid) > limit {
        return Err(Errno::EAGAIN);
    }
    ctx.thread
        .proc
        .nproc_exceeded
        .store(false, Ordering::Release);
    Ok(())
}

/// An exec from a thread that is not the leader takes the leader's ID: the leader left the
/// table, and the thread's old ID leaves the table and its PID namespaces.
pub fn take_leader_id(ctx: &mut ThreadContext) {
    let old = ctx.thread.id();
    let pid = ctx.process.id();
    if old == pid {
        return;
    }
    ctx.thread.set_id(pid);
    {
        let mut t = ctx.kernel.table.lock();
        drop(t.remove_thread(old));
        t.insert_thread(Arc::clone(&ctx.thread));
    }
    ctx.process.pidns().detach(old);
    // The thread's old ID went: its `PIDFD_THREAD` pidfds read.
    ctx.thread.proc.pidfd.renew(&**ctx.kernel.host());
    let mut s = ctx.process.state.lock();
    s.leader_ended = false;
    for c in &s.children {
        let mut cs = c.state.lock();
        if cs.creator_tid == old {
            cs.creator_tid = pid;
        }
    }
    drop(s);
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
