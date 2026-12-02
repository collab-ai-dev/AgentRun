//! Tenant seccomp filters: `seccomp` and `prctl(PR_SET_SECCOMP)`, strict mode, the filter chain of
//! a thread with its always-allow cache and its three "filter allows" flags, the sync of a filter
//! to every thread of the process, the filter step of each call with its actions, and the spawn's
//! filter.
//!
//! A chain is immutable: each filter links to the one installed before it, so a thread that
//! takes another's chain shares it, and a chain descends from another when the other is one of its
//! links.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::bpf::{self, Insn};
use crate::context::ThreadContext;
use crate::io::user;
use crate::platform::{Errno, SysResult};
use crate::ptrace::{PTRACE_EVENT_SECCOMP, PTRACE_O_TRACESECCOMP};
use crate::signals::{AUDIT_ARCH_X86_64, SIGKILL, SIGSYS, SYS_SECCOMP, SigInfo};
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_ADMIN;
use crate::task::thread::{END_FREE, SECCOMP_FILTER, SECCOMP_STRICT, WORK_SECCOMP_MASK};
use crate::task::{Credentials, ExitStatus, Thread};

/// `seccomp` operations.
pub const SECCOMP_SET_MODE_STRICT: u32 = 0;
pub const SECCOMP_SET_MODE_FILTER: u32 = 1;
pub const SECCOMP_GET_ACTION_AVAIL: u32 = 2;
pub const SECCOMP_GET_NOTIF_SIZES: u32 = 3;

/// Filter flags.
pub const FLAG_TSYNC: u32 = 1;
pub const FLAG_LOG: u32 = 2;
pub const FLAG_SPEC_ALLOW: u32 = 4;
pub const FLAG_NEW_LISTENER: u32 = 8;
pub const FLAG_TSYNC_ESRCH: u32 = 16;
pub const FLAG_WAIT_KILLABLE_RECV: u32 = 32;
/// Every flag the kernel knows.
const FLAGS_KNOWN: u32 = 0x3f;

/// Filter actions.
pub const RET_KILL_PROCESS: u32 = 0x8000_0000;
pub const RET_KILL_THREAD: u32 = 0;
pub const RET_TRAP: u32 = 0x0003_0000;
pub const RET_ERRNO: u32 = 0x0005_0000;
pub const RET_USER_NOTIF: u32 = 0x7fc0_0000;
pub const RET_TRACE: u32 = 0x7ff0_0000;
pub const RET_LOG: u32 = 0x7ffc_0000;
pub const RET_ALLOW: u32 = 0x7fff_0000;
/// The action bits and the data bits of a filter's answer.
pub const RET_ACTION_FULL: u32 = 0xffff_0000;
pub const RET_DATA: u32 = 0xffff;
/// The eight actions `SECCOMP_GET_ACTION_AVAIL` takes.
pub const ACTIONS: [u32; 8] = [
    RET_KILL_PROCESS,
    RET_KILL_THREAD,
    RET_TRAP,
    RET_ERRNO,
    RET_USER_NOTIF,
    RET_TRACE,
    RET_LOG,
    RET_ALLOW,
];
/// The largest errno an `ERRNO` action answers.
pub const MAX_ERRNO: u32 = 4095;

/// The instructions of a chain, with 4 more for each filter, that a new filter may bring it to.
pub const MAX_PATH_INSNS: usize = 32_768;
/// The call numbers the always-allow cache covers.
pub const CACHED_NUMBERS: u32 = 512;
/// What `SECCOMP_GET_NOTIF_SIZES` answers: the sizes of `seccomp_notif`, `seccomp_notif_resp`
/// and `seccomp_data`.
pub const NOTIF_SIZES: [u16; 3] = [80, 24, 64];

/// The calls strict mode allows.
pub const STRICT_CALLS: [u32; 4] = [nr::READ, nr::WRITE, nr::EXIT, nr::RT_SIGRETURN];
/// The calls the switcher answers by value.
const ANSWERED_CALLS: [u32; 4] = [nr::GETPID, nr::GETTID, nr::SCHED_YIELD, nr::FUTEX];
/// The file calls the switcher answers.
const FILE_CALLS: [u32; 4] = [nr::READ, nr::PREAD64, nr::LSEEK, nr::FSTAT];

/// `PR_SET_SECCOMP`'s modes.
const MODE_STRICT: u64 = 1;
const MODE_FILTER: u64 = 2;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::SECCOMP, seccomp);
}

/// A checked program and the numbers below 512 it allows whatever the call's arguments.
#[derive(Debug)]
pub struct Prepared {
    insns: Box<[Insn]>,
    always: [u64; 8],
}

/// Decodes and checks a program of 8-byte instructions (`EINVAL`), and runs it for each number
/// below 512 knowing only the number and the architecture.
pub fn prepare(program: &[u8]) -> SysResult<Prepared> {
    if program.is_empty() || !program.len().is_multiple_of(8) {
        return Err(Errno::EINVAL);
    }
    let mut insns = bpf::decode(program);
    bpf::check(&mut insns)?;
    let mut always = [0u64; 8];
    for n in 0..CACHED_NUMBERS {
        let allows = bpf::constant_answer(&insns, n)
            .is_some_and(|r| matches!(r & RET_ACTION_FULL, RET_ALLOW | RET_LOG));
        if allows {
            always[(n / 64) as usize] |= 1 << (n % 64);
        }
    }
    Ok(Prepared {
        insns: insns.into_boxed_slice(),
        always,
    })
}

/// One filter of a chain, with what the chain from it down holds.
pub struct Filter {
    insns: Box<[Insn]>,
    log: bool,
    prev: Option<Arc<Filter>>,
    /// The numbers below 512 every filter of the chain allows whatever the arguments.
    always: [u64; 8],
    /// Filters in the chain.
    count: u32,
    /// The chain's instructions with 4 more for each filter.
    cost: usize,
}

impl fmt::Debug for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Filter")
            .field("insns", &self.insns.len())
            .field("log", &self.log)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl Filter {
    /// A filter on `prev`; `ENOMEM` when the chain would pass 32,768 instructions, counting 4
    /// more for each filter already installed.
    pub fn link(p: Prepared, prev: Option<Arc<Filter>>, log: bool) -> SysResult<Filter> {
        let before = prev.as_ref().map_or(0, |f| f.cost);
        if p.insns.len() + before > MAX_PATH_INSNS {
            return Err(Errno::ENOMEM);
        }
        let mut always = p.always;
        if let Some(f) = &prev {
            for (a, b) in always.iter_mut().zip(f.always.iter()) {
                *a &= b;
            }
        }
        Ok(Filter {
            cost: p.insns.len() + 4 + before,
            count: prev.as_ref().map_or(0, |f| f.count) + 1,
            insns: p.insns,
            log,
            prev,
            always,
        })
    }

    /// Filters in the chain from this one down.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Whether the filter was installed with `SECCOMP_FILTER_FLAG_LOG` (kept, never read).
    pub fn log(&self) -> bool {
        self.log
    }

    /// Whether every filter of the chain allows call `nr` whatever its arguments.
    pub fn always_allows(&self, nr: u32) -> bool {
        nr < CACHED_NUMBERS && self.always[(nr / 64) as usize] & (1 << (nr % 64)) != 0
    }

    /// The three "filter allows" flags: every call the switcher answers by value, every file call
    /// it answers, `write`.
    pub fn allows(&self) -> (bool, bool, bool) {
        (
            ANSWERED_CALLS.iter().all(|&n| self.always_allows(n)),
            FILE_CALLS.iter().all(|&n| self.always_allows(n)),
            self.always_allows(nr::WRITE),
        )
    }

    /// Whether `other` is this filter or one below it.
    pub fn descends_from(&self, other: &Filter) -> bool {
        let mut at = Some(self);
        while let Some(f) = at {
            if std::ptr::eq(f, other) {
                return true;
            }
            at = f.prev.as_deref();
        }
        false
    }

    /// Runs every filter of the chain, newest first; the most severe action wins (a signed
    /// compare of the action bits), the first of equals.
    pub fn run(&self, data: &[u32; bpf::DATA_WORDS]) -> u32 {
        let mut ret = RET_ALLOW;
        let mut at = Some(self);
        while let Some(f) = at {
            let cur = bpf::run(&f.insns, data);
            if ((cur & RET_ACTION_FULL) as i32) < ((ret & RET_ACTION_FULL) as i32) {
                ret = cur;
            }
            at = f.prev.as_deref();
        }
        ret
    }
}

/// Step 3 of a spawn: checks and compiles a classic BPF program of 8-byte instructions (`EINVAL`
/// for an empty, cut or bad program).
pub fn compile_filter(program: &[u8], log: bool) -> SysResult<Filter> {
    Filter::link(prepare(program)?, None, log)
}

/// Step 9 of a spawn: installs the filter (mode 2) with its flags.
pub fn install_filter(thread: &Thread, filter: Filter) {
    let filter = Arc::new(filter);
    let (a, f, w) = filter.allows();
    let old = thread.proc.filter.swap(Some(filter));
    thread.set_work(
        (thread.work() & !WORK_SECCOMP_MASK) | SECCOMP_FILTER,
        a,
        f,
        w,
    );
    drop(old);
}

/// A new thread of the process, as it joins the thread set under the state lock: it takes the
/// caller's filter and `no_new_privs` a second time, so a sync made since its making reaches it.
pub fn join(caller: &Thread, thread: &Thread) {
    let chain = caller.proc.filter.lock().clone();
    let (a, f, w) = caller.filter_allows();
    let mode = caller.work() & WORK_SECCOMP_MASK;
    let old = thread.proc.filter.swap(chain);
    thread.set_work((thread.work() & !WORK_SECCOMP_MASK) | mode, a, f, w);
    drop(old);
    let creds = caller.creds.get();
    if creds.no_new_privs && !thread.creds.get().no_new_privs {
        drop(thread.creds.commit(creds));
        thread.creds.adopt_id(&caller.creds);
    }
}

/// `seccomp`: the operation and the flags are `unsigned int`s.
pub fn seccomp(ctx: &mut ThreadContext) -> SysResult<u64> {
    let op = ctx.arg_u32(0);
    let flags = ctx.arg_u32(1);
    let uargs = ctx.arg(2);
    match op {
        SECCOMP_SET_MODE_STRICT => {
            if flags != 0 || uargs != 0 {
                return Err(Errno::EINVAL);
            }
            set_strict(ctx)
        }
        SECCOMP_SET_MODE_FILTER => set_filter(ctx, flags, uargs),
        SECCOMP_GET_ACTION_AVAIL => {
            if flags != 0 {
                return Err(Errno::EINVAL);
            }
            let action = user::read_u32(ctx, uargs)?;
            if ACTIONS.contains(&action) {
                Ok(0)
            } else {
                Err(Errno::EOPNOTSUPP)
            }
        }
        SECCOMP_GET_NOTIF_SIZES => {
            if flags != 0 {
                return Err(Errno::EINVAL);
            }
            let mut b = [0u8; 6];
            for (i, s) in NOTIF_SIZES.iter().enumerate() {
                b[2 * i..2 * i + 2].copy_from_slice(&s.to_ne_bytes());
            }
            user::write(ctx, uargs, &b)?;
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `prctl(PR_SET_SECCOMP, mode, filter)`: mode 1 is strict mode, mode 2 a filter with no flag.
pub fn prctl_set(ctx: &mut ThreadContext, mode: u64, filter: u64) -> SysResult<u64> {
    match mode {
        MODE_STRICT => set_strict(ctx),
        MODE_FILTER => set_filter(ctx, 0, filter),
        _ => Err(Errno::EINVAL),
    }
}

/// Strict mode for the calling thread alone; `EINVAL` for a thread in filter mode.
fn set_strict(ctx: &mut ThreadContext) -> SysResult<u64> {
    let _s = ctx.process.state.lock();
    let work = ctx.thread.work();
    if work & WORK_SECCOMP_MASK == SECCOMP_FILTER {
        return Err(Errno::EINVAL);
    }
    ctx.thread.set_work(
        (work & !WORK_SECCOMP_MASK) | SECCOMP_STRICT,
        false,
        false,
        false,
    );
    Ok(0)
}

/// Filter mode: the flags, the program's header and instructions, then the attach.
fn set_filter(ctx: &mut ThreadContext, flags: u32, uargs: u64) -> SysResult<u64> {
    // The flags.
    if flags & !FLAGS_KNOWN != 0
        || (flags & FLAG_TSYNC != 0
            && flags & FLAG_NEW_LISTENER != 0
            && flags & FLAG_TSYNC_ESRCH == 0)
        || (flags & FLAG_WAIT_KILLABLE_RECV != 0 && flags & FLAG_NEW_LISTENER == 0)
    {
        return Err(Errno::EINVAL);
    }
    // No process answers for a filter: no listener is made.
    if flags & FLAG_NEW_LISTENER != 0 {
        return Err(Errno::EINVAL);
    }
    if ctx.thread.work() & WORK_SECCOMP_MASK == SECCOMP_STRICT {
        return Err(Errno::EINVAL);
    }
    // The program.
    let mut head = [0u8; 4];
    user::read(ctx, uargs, &mut head)?;
    let len = usize::from(u16::from_ne_bytes([head[0], head[1]]));
    if len == 0 || len > bpf::MAX_INSNS {
        return Err(Errno::EINVAL);
    }
    let creds = ctx.thread.creds.get();
    if !creds.no_new_privs && !creds.has(CAP_SYS_ADMIN) {
        return Err(Errno::EACCES);
    }
    drop(creds);
    let addr = user::read_u64(ctx, uargs.wrapping_add(8))?;
    if addr == 0 {
        return Err(Errno::EINVAL);
    }
    let mut program = vec![0u8; 8 * len];
    user::read(ctx, addr, &mut program)?;
    let prepared = prepare(&program)?;
    attach(ctx, prepared, flags)
}

/// Whether a thread has begun its end.
fn ending(t: &Thread) -> bool {
    !t.alive() || t.proc.exit_begun.load(Ordering::SeqCst) || t.end_word() != END_FREE
}

/// The attach, under the process state lock: the bound of the chain (`ENOMEM`); with `TSYNC`,
/// every other thread that has not begun its end must have no filter or one the new chain
/// descends from, and no strict mode, else the call answers that thread's ID in the caller's PID
/// namespace (`ESRCH` with `TSYNC_ESRCH`, or where the namespace has none). Then the caller and,
/// with `TSYNC`, every other such thread take the chain (and the caller's `no_new_privs`); after
/// the lock each of them is kicked out of its address space.
fn attach(ctx: &mut ThreadContext, prepared: Prepared, flags: u32) -> SysResult<u64> {
    let mut kick: Vec<Arc<Thread>> = Vec::new();
    let mut old_creds: Vec<Arc<Credentials>> = Vec::new();
    let mut old_filters: Vec<Option<Arc<Filter>>> = Vec::new();
    {
        let s = ctx.process.state.lock();
        if ctx.thread.work() & WORK_SECCOMP_MASK == SECCOMP_STRICT {
            return Err(Errno::EINVAL);
        }
        let prev = ctx.thread.proc.filter.lock().clone();
        let chain = Arc::new(Filter::link(prepared, prev.clone(), flags & FLAG_LOG != 0)?);
        let others: Vec<Arc<Thread>> = if flags & FLAG_TSYNC != 0 {
            s.threads
                .iter()
                .filter(|t| !Arc::ptr_eq(t, &ctx.thread) && !ending(t))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        for t in &others {
            let ok = match t.work() & WORK_SECCOMP_MASK {
                0 => true,
                SECCOMP_FILTER => {
                    let theirs = t.proc.filter.lock().clone();
                    match (&theirs, &prev) {
                        (None, _) => true,
                        (Some(f), Some(p)) => p.descends_from(f),
                        (Some(_), None) => false,
                    }
                }
                _ => false,
            };
            if !ok {
                let id = ctx.process.pidns().local_id(t.id());
                return match id {
                    Some(id) if flags & FLAG_TSYNC_ESRCH == 0 && id > 0 => Ok(id as u64),
                    _ => Err(Errno::ESRCH),
                };
            }
        }
        let (a, f, w) = chain.allows();
        old_filters.push(ctx.thread.proc.filter.swap(Some(Arc::clone(&chain))));
        let work = ctx.thread.work();
        ctx.thread
            .set_work((work & !WORK_SECCOMP_MASK) | SECCOMP_FILTER, a, f, w);
        let caller_creds = ctx.thread.creds.get();
        for t in others {
            old_filters.push(t.proc.filter.swap(Some(Arc::clone(&chain))));
            if caller_creds.no_new_privs {
                let theirs = t.creds.get();
                if !theirs.no_new_privs {
                    let mut n = (*theirs).clone();
                    n.no_new_privs = true;
                    let n = Arc::new(n);
                    old_creds.push(t.creds.commit(Arc::clone(&n)));
                    if t.id() == ctx.process.id() {
                        old_creds.push(ctx.process.set_credentials(n));
                    }
                }
            }
            let work = t.work();
            t.set_work((work & !WORK_SECCOMP_MASK) | SECCOMP_FILTER, a, f, w);
            kick.push(t);
        }
    }
    drop(old_creds);
    drop(old_filters);
    for t in kick {
        t.kick(ctx.kernel.log());
    }
    Ok(0)
}

/// Step 3 of a call while the work word has a seccomp mode: strict mode or the filters. Answers
/// whether the call is finished, with no dispatch.
pub fn step(ctx: &mut ThreadContext) -> bool {
    match ctx.thread.work() & WORK_SECCOMP_MASK {
        SECCOMP_STRICT => strict(ctx),
        SECCOMP_FILTER => filter(ctx, false),
        _ => false,
    }
}

/// Strict mode allows `read`, `write`, `exit` and `rt_sigreturn`; any other call ends the process
/// by `SIGKILL`.
fn strict(ctx: &mut ThreadContext) -> bool {
    if STRICT_CALLS.contains(&(ctx.call.nr as u32)) {
        return false;
    }
    super::exit_group(
        ctx,
        ExitStatus::Signaled {
            signo: SIGKILL,
            core: false,
        },
    );
    true
}

/// Runs the chain on the call, unless the cache says every filter allows its number.
fn filter(ctx: &mut ThreadContext, recheck: bool) -> bool {
    let nr = ctx.call.nr as u32;
    let chain = {
        let held = ctx.thread.proc.filter.lock();
        match held.as_ref() {
            Some(f) if !f.always_allows(nr) => Arc::clone(f),
            _ => return false,
        }
    };
    let data = bpf::data(nr, ctx.regs.rip, &ctx.regs.args());
    let ret = chain.run(&data);
    drop(chain);
    act(ctx, ret, recheck)
}

/// The action of a filter's answer.
fn act(ctx: &mut ThreadContext, ret: u32, recheck: bool) -> bool {
    let data = ret & RET_DATA;
    match ret & RET_ACTION_FULL {
        RET_ALLOW | RET_LOG => false,
        RET_ERRNO => {
            ctx.set_final_rax((-i64::from(data.min(MAX_ERRNO))) as u64);
            true
        }
        RET_TRACE if recheck => false,
        RET_TRACE => trace(ctx, data),
        RET_USER_NOTIF => {
            ctx.set_final_rax(Errno::ENOSYS.to_rax());
            true
        }
        RET_TRAP => {
            trap(ctx, data);
            true
        }
        RET_KILL_THREAD if kill_thread(ctx) => true,
        _ => {
            super::exit_group(
                ctx,
                ExitStatus::Signaled {
                    signo: SIGSYS,
                    core: true,
                },
            );
            true
        }
    }
}

/// `TRAP`: `rax` keeps the call number, and `SIGSYS` is forced with the filter's data as errno,
/// `SYS_SECCOMP`, the call's address, the number and the architecture.
fn trap(ctx: &mut ThreadContext, data: u32) {
    let nr = ctx.call.nr as u32;
    ctx.set_final_rax(ctx.call.orig_rax);
    let info = SigInfo {
        signo: SIGSYS,
        errno: data as i32,
        code: SYS_SECCOMP,
        addr: ctx.regs.rip,
        value: u64::from(nr) | (u64::from(AUDIT_ARCH_X86_64) << 32),
        ..SigInfo::default()
    };
    crate::signals::force_signal(ctx, info);
}

/// `KILL_THREAD` while another thread of the process lives: this thread ends (with `SIGSYS` as
/// its status, should it be the last to begin its end). Answers false for the last live thread,
/// which ends the process instead.
fn kill_thread(ctx: &mut ThreadContext) -> bool {
    {
        let mut s = ctx.process.state.lock();
        let others = s.threads.iter().any(|t| {
            !Arc::ptr_eq(t, &ctx.thread) && t.alive() && !t.proc.exit_begun.load(Ordering::SeqCst)
        });
        if !others {
            return false;
        }
        ctx.thread.proc.exit_begun.store(true, Ordering::SeqCst);
        let all = s
            .threads
            .iter()
            .all(|t| t.proc.exit_begun.load(Ordering::SeqCst));
        if all {
            s.proc.exit_status = Some(ExitStatus::Signaled {
                signo: SIGSYS,
                core: false,
            });
        }
    }
    ctx.result.ends = true;
    true
}

/// `TRACE`: with a tracer that asked for the seccomp event, `rax` is `-ENOSYS` and the thread
/// takes the event stop with the filter's data; the call ends when the thread is killed or its
/// process ends, or when the tracer set the call number below 0 (`rax` then stays as the tracer
/// left it); otherwise the filters run again on the number the tracer left, and a second `TRACE`
/// runs the call. Without such a tracer the call answers `-ENOSYS`.
fn trace(ctx: &mut ThreadContext, data: u32) -> bool {
    let wanted = ctx
        .thread
        .ptrace
        .get()
        .is_some_and(|t| t.options() & PTRACE_O_TRACESECCOMP != 0);
    if !wanted {
        ctx.set_final_rax(Errno::ENOSYS.to_rax());
        return true;
    }
    ctx.regs.rax = Errno::ENOSYS.to_rax();
    crate::ptrace::event(ctx, PTRACE_EVENT_SECCOMP, u64::from(data));
    let ended = crate::signals::pending_for(&ctx.thread, &ctx.process, SIGKILL)
        || ctx.process.state.lock().exiting.is_some();
    if ended || (ctx.call.orig_rax as u32 as i32) < 0 {
        ctx.result.rax_final = true;
        return true;
    }
    ctx.call.nr = ctx.call.orig_rax;
    filter(ctx, true)
}

#[cfg(test)]
#[path = "filter.test.rs"]
mod tests;
