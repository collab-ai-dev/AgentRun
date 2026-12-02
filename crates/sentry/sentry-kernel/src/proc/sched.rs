//! Scheduling: the policy, priority, nice, reset-on-fork and I/O priority of each thread, kept in
//! its scheduling word, and the calls that read and change them; the guest calls on a thread's
//! sentry thread (its nice, never below 0; its CPU mask; its round-robin interval); `getcpu` and
//! `sched_yield`.
//!
//! A tenant thread is a thread of the sentry and must not run ahead of the guest's own processes:
//! its sentry thread's guest nice is `max(nice, 0)`, and real-time and deadline policies answer
//! `EPERM` after every check of their parameters. No tenant holds `CAP_SYS_NICE`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::{ThreadContext, published};
use crate::platform::{Answer, Errno, Host, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_ADMIN;
use crate::task::rlimit::RLIMIT_NICE;
use crate::task::{Process, Thread};

pub const SCHED_NORMAL: u32 = 0;
pub const SCHED_FIFO: u32 = 1;
pub const SCHED_RR: u32 = 2;
pub const SCHED_BATCH: u32 = 3;
pub const SCHED_IDLE: u32 = 5;
pub const SCHED_DEADLINE: u32 = 6;
pub const SCHED_EXT: u32 = 7;
/// The flag of a policy that resets at a fork.
pub const SCHED_RESET_ON_FORK: u32 = 0x4000_0000;

pub const SCHED_FLAG_RESET_ON_FORK: u64 = 0x01;
pub const SCHED_FLAG_KEEP_POLICY: u64 = 0x08;
pub const SCHED_FLAG_KEEP_PARAMS: u64 = 0x10;
pub const SCHED_FLAG_UTIL_CLAMP_MIN: u64 = 0x20;
pub const SCHED_FLAG_UTIL_CLAMP_MAX: u64 = 0x40;
/// Every flag a tenant may name.
pub const SCHED_FLAG_ALL: u64 = 0x7f;

/// `struct sched_attr`: its first size and its whole size.
pub const SCHED_ATTR_SIZE_VER0: u32 = 48;
pub const SCHED_ATTR_SIZE: u32 = 56;
/// The largest attribute size: one page.
pub const SCHED_ATTR_MAX: u32 = 4096;

pub const PRIO_PROCESS: i32 = 0;
pub const PRIO_PGRP: i32 = 1;
pub const PRIO_USER: i32 = 2;

pub const IOPRIO_WHO_PROCESS: i32 = 1;
pub const IOPRIO_WHO_PGRP: i32 = 2;
pub const IOPRIO_WHO_USER: i32 = 3;
pub const IOPRIO_CLASS_NONE: u32 = 0;
pub const IOPRIO_CLASS_RT: u32 = 1;
pub const IOPRIO_CLASS_BE: u32 = 2;
pub const IOPRIO_CLASS_IDLE: u32 = 3;
const IOPRIO_CLASS_SHIFT: u32 = 13;

/// The CPU mask the affinity calls move at most.
pub const AFFINITY_MAX: usize = 1024;

/// The bounds of a deadline period, from the kernel's defaults: 100 us and 2^22 us.
const DL_PERIOD_MIN_NS: u64 = 100_000;
const DL_PERIOD_MAX_NS: u64 = (1 << 22) * 1000;

/// A thread's scheduling word, unpacked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sched {
    pub policy: u32,
    /// The real-time priority.
    pub priority: u32,
    pub nice: i32,
    pub reset_on_fork: bool,
    pub ioprio: u32,
}

impl Sched {
    /// The scheduling word of `thread`.
    pub fn of(thread: &Thread) -> Sched {
        Sched::from_word(thread.sched.load(Ordering::Relaxed))
    }

    pub fn from_word(w: u64) -> Sched {
        Sched {
            policy: (w & 0xff) as u32,
            priority: ((w >> 8) & 0xff) as u32,
            nice: i32::from(((w >> 16) & 0xff) as u8 as i8),
            reset_on_fork: w & (1 << 24) != 0,
            ioprio: ((w >> 32) & 0xffff) as u32,
        }
    }

    pub fn word(&self) -> u64 {
        u64::from(self.policy & 0xff)
            | (u64::from(self.priority & 0xff) << 8)
            | (u64::from(self.nice as i8 as u8) << 16)
            | (u64::from(self.reset_on_fork) << 24)
            | (u64::from(self.ioprio & 0xffff) << 32)
    }

    /// The guest nice of the thread's sentry thread: never below 0.
    pub fn guest_nice(&self) -> i32 {
        self.nice.max(0)
    }

    /// The I/O priority `ioprio_get` reads: the stored one, or for class none the class and
    /// level the nice and the policy give.
    pub fn io_priority(&self) -> u32 {
        if self.ioprio >> IOPRIO_CLASS_SHIFT & 7 != IOPRIO_CLASS_NONE {
            return self.ioprio;
        }
        let class = match self.policy {
            SCHED_IDLE => IOPRIO_CLASS_IDLE,
            SCHED_FIFO | SCHED_RR => IOPRIO_CLASS_RT,
            _ => IOPRIO_CLASS_BE,
        };
        (class << IOPRIO_CLASS_SHIFT) | ((self.nice + 20) / 5) as u32
    }

    /// The `priority` field of `/proc/<pid>/stat`: `20 + nice`, or `-1 - priority` for a
    /// real-time policy.
    pub fn stat_priority(&self) -> i64 {
        if rt_policy(self.policy) {
            -1 - i64::from(self.priority)
        } else {
            20 + i64::from(self.nice)
        }
    }
}

/// Stores `new` as the scheduling word of `thread` and gives its sentry thread the new guest
/// nice where it changed.
fn store(host: &dyn Host, thread: &Thread, new: Sched) {
    let old = Sched::from_word(thread.sched.swap(new.word(), Ordering::Relaxed));
    if old.guest_nice() != new.guest_nice()
        && let Some(tid) = host_tid(host, thread)
    {
        let _ = host.set_nice(tid, new.guest_nice());
    }
}

/// The start of a new task's sentry thread: it sets its guest nice when the nice it inherited
/// asks one other than every sentry thread's.
pub fn start_thread(host: &dyn Host, thread: &Thread) {
    let nice = Sched::of(thread).guest_nice();
    if nice != 0 {
        let _ = host.set_nice(0, nice);
    }
}

/// A thread's host thread ID: while it has none, a thread that lives yields and looks again; an
/// ended one has none.
pub fn host_tid(host: &dyn Host, thread: &Thread) -> Option<i32> {
    loop {
        let tid = thread.host_tid();
        if tid != 0 {
            return Some(tid);
        }
        if !thread.alive() {
            return None;
        }
        host.sched_yield();
    }
}

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::SCHED_YIELD, sched_yield);
    table.handle(nr::GETPRIORITY, getpriority);
    table.handle(nr::SETPRIORITY, setpriority);
    table.handle(nr::SCHED_SETPARAM, sched_setparam);
    table.handle(nr::SCHED_GETPARAM, sched_getparam);
    table.handle(nr::SCHED_SETSCHEDULER, sched_setscheduler);
    table.handle(nr::SCHED_GETSCHEDULER, sched_getscheduler);
    table.handle(nr::SCHED_GET_PRIORITY_MAX, sched_get_priority_max);
    table.handle(nr::SCHED_GET_PRIORITY_MIN, sched_get_priority_min);
    table.handle(nr::SCHED_RR_GET_INTERVAL, sched_rr_get_interval);
    table.handle(nr::SCHED_SETAFFINITY, sched_setaffinity);
    table.handle(nr::SCHED_GETAFFINITY, sched_getaffinity);
    table.handle(nr::SCHED_SETATTR, sched_setattr);
    table.handle(nr::SCHED_GETATTR, sched_getattr);
    table.handle(nr::IOPRIO_SET, ioprio_set);
    table.handle(nr::IOPRIO_GET, ioprio_get);
    table.handle(nr::GETCPU, getcpu);
}

fn rt_policy(policy: u32) -> bool {
    policy == SCHED_FIFO || policy == SCHED_RR
}

fn fair_policy(policy: u32) -> bool {
    policy == SCHED_NORMAL || policy == SCHED_BATCH
}

fn valid_policy(policy: u32) -> bool {
    matches!(
        policy,
        SCHED_NORMAL | SCHED_FIFO | SCHED_RR | SCHED_BATCH | SCHED_IDLE | SCHED_DEADLINE
    )
}

fn write_bytes(ctx: &ThreadContext, addr: u64, b: &[u8]) -> SysResult<()> {
    ctx.space.write(addr, b).map_err(|_| Errno::EFAULT)
}

fn read_bytes(ctx: &ThreadContext, addr: u64, b: &mut [u8]) -> SysResult<()> {
    ctx.space.read(addr, b).map_err(|_| Errno::EFAULT)
}

/// The thread a scheduling call names: 0 the caller, else a thread ID of the caller's PID
/// namespace (`ESRCH`).
fn target(ctx: &ThreadContext, pid: i32) -> SysResult<Arc<Thread>> {
    if pid == 0 {
        return Ok(Arc::clone(&ctx.thread));
    }
    let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
    let t = ctx
        .kernel
        .table
        .lock()
        .thread(global)
        .cloned()
        .ok_or(Errno::ESRCH)?;
    Ok(t)
}

/// The soft `RLIMIT_NICE` of a thread's process.
fn nice_limit(thread: &Thread) -> u64 {
    thread
        .process()
        .map_or(0, |p| p.state.lock().rlimits.get(RLIMIT_NICE).soft)
}

/// Whether the target's `RLIMIT_NICE` lets it take `nice`: `20 - nice` within the limit.
fn nice_allowed(thread: &Thread, nice: i32) -> bool {
    (20 - nice) as u64 <= nice_limit(thread)
}

/// The caller's effective user is the target's real or effective one.
fn same_owner(ctx: &ThreadContext, thread: &Thread) -> bool {
    let me = ctx.thread.creds.get();
    let them = thread.creds.get();
    me.euid == them.euid || me.euid == them.ruid
}

/// `CAP_SYS_NICE`, which no tenant holds in the first user namespace.
const CAP_SYS_NICE: u32 = 23;

/// The same owner, or `CAP_SYS_NICE` over the target's user namespace (a namespace a process
/// made gives every capability over itself).
fn owner_or_nice(ctx: &ThreadContext, thread: &Thread) -> bool {
    same_owner(ctx, thread)
        || ctx
            .thread
            .creds
            .get()
            .capable_over(&thread.creds.get().userns, CAP_SYS_NICE)
}

/// `sched_yield`: the sentry thread yields, then the switcher may answer the thread's later calls
/// with the guest's own yield.
pub fn sched_yield(ctx: &mut ThreadContext) -> SysResult<u64> {
    ctx.kernel.host().sched_yield();
    if ctx.answers.published & published::YIELD == 0
        && ctx.thread.work() == 0
        && ctx
            .space
            .publish(u64::from(nr::SCHED_YIELD), Some(Answer::Yield))
    {
        ctx.answers.published |= published::YIELD;
    }
    Ok(0)
}

/// The threads `which` and `who` name for the priority calls: one thread, every thread of a
/// process group's processes, or every thread of a real user that the caller's namespace shows.
fn priority_targets(ctx: &ThreadContext, which: i32, who: i32) -> Vec<Arc<Thread>> {
    match which {
        PRIO_PROCESS => target(ctx, who).map(|t| vec![t]).unwrap_or_default(),
        PRIO_PGRP => {
            let pgid = if who == 0 {
                ctx.process.state.lock().pgid
            } else {
                match ctx.process.pidns().global_id(who) {
                    Some(g) => g,
                    None => return Vec::new(),
                }
            };
            let processes: Vec<Arc<Process>> =
                ctx.kernel.table.lock().processes().cloned().collect();
            processes
                .iter()
                .filter(|p| p.state.lock().pgid == pgid)
                .flat_map(|p| p.threads())
                .collect()
        }
        _ => {
            let uid = if who == 0 {
                ctx.thread.creds.get().ruid
            } else {
                who as u32
            };
            let threads: Vec<Arc<Thread>> = ctx.kernel.table.lock().threads().cloned().collect();
            threads
                .into_iter()
                .filter(|t| t.alive() && t.creds.get().ruid == uid)
                .filter(|t| ctx.process.pidns().local_id(t.id()).is_some())
                .collect()
        }
    }
}

/// `getpriority`: `20 - nice`, the highest over the targets.
pub fn getpriority(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, who) = (ctx.arg_i32(0), ctx.arg_i32(1));
    if !(PRIO_PROCESS..=PRIO_USER).contains(&which) {
        return Err(Errno::EINVAL);
    }
    priority_targets(ctx, which, who)
        .iter()
        .map(|t| (20 - Sched::of(t).nice) as u64)
        .max()
        .ok_or(Errno::ESRCH)
}

/// `setpriority`: the nice clamped to -20..19 on each target; another owner `EPERM`; a lower
/// nice than the target's `RLIMIT_NICE` allows `EACCES`. The error of the last refused target
/// stands; a success clears only "no target".
pub fn setpriority(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, who) = (ctx.arg_i32(0), ctx.arg_i32(1));
    let nice = ctx.arg_i32(2).clamp(-20, 19);
    if !(PRIO_PROCESS..=PRIO_USER).contains(&which) {
        return Err(Errno::EINVAL);
    }
    let host = Arc::clone(ctx.kernel.host());
    let mut answer = Err(Errno::ESRCH);
    for t in priority_targets(ctx, which, who) {
        let cur = Sched::of(&t);
        if !owner_or_nice(ctx, &t) {
            answer = Err(Errno::EPERM);
            continue;
        }
        if nice < cur.nice && !nice_allowed(&t, nice) {
            answer = Err(Errno::EACCES);
            continue;
        }
        store(&*host, &t, Sched { nice, ..cur });
        if answer == Err(Errno::ESRCH) {
            answer = Ok(0);
        }
    }
    answer
}

/// What a set of the scheduler asks.
#[derive(Clone, Copy, Debug, Default)]
struct Attr {
    /// `None` keeps the thread's policy (`sched_setparam`, `KEEP_POLICY`).
    policy: Option<u32>,
    flags: u64,
    nice: i32,
    priority: u32,
    runtime: u64,
    deadline: u64,
    period: u64,
    util_min: u32,
    util_max: u32,
}

/// A deadline triple the kernel takes.
fn deadline_valid(a: &Attr) -> bool {
    if a.deadline == 0 || a.runtime < (1 << 10) {
        return false;
    }
    if a.deadline & (1 << 63) != 0 || a.period & (1 << 63) != 0 {
        return false;
    }
    let period = if a.period == 0 { a.deadline } else { a.period };
    if period < a.deadline || a.deadline < a.runtime {
        return false;
    }
    (DL_PERIOD_MIN_NS..=DL_PERIOD_MAX_NS).contains(&period)
}

/// The kernel's checks of a set, in its order, then the sentry's refusal of real-time and
/// deadline policies; the stored word changes on success.
fn set_scheduler(ctx: &ThreadContext, t: &Thread, a: Attr) -> SysResult<u64> {
    let cur = Sched::of(t);
    let (policy, reset) = match a.policy {
        None => (cur.policy, cur.reset_on_fork),
        Some(p) => {
            if !valid_policy(p) {
                return Err(Errno::EINVAL);
            }
            (p, a.flags & SCHED_FLAG_RESET_ON_FORK != 0)
        }
    };
    if a.flags & !SCHED_FLAG_ALL != 0 {
        return Err(Errno::EINVAL);
    }
    if a.priority > 99 {
        return Err(Errno::EINVAL);
    }
    if (policy == SCHED_DEADLINE && !deadline_valid(&a)) || rt_policy(policy) != (a.priority != 0) {
        return Err(Errno::EINVAL);
    }
    // The checks of a caller without `CAP_SYS_NICE`, which no tenant holds.
    let rtprio_limit = 0;
    let mut refused = false;
    if fair_policy(policy) && a.nice < cur.nice && !nice_allowed(t, a.nice) {
        refused = true;
    }
    if rt_policy(policy)
        && ((policy != cur.policy && rtprio_limit == 0)
            || (a.priority > cur.priority && a.priority > rtprio_limit))
    {
        refused = true;
    }
    if policy == SCHED_DEADLINE {
        refused = true;
    }
    if cur.policy == SCHED_IDLE && policy != SCHED_IDLE && !nice_allowed(t, cur.nice) {
        refused = true;
    }
    if !same_owner(ctx, t) || (cur.reset_on_fork && !reset) {
        refused = true;
    }
    // A tenant thread never runs ahead of the guest's own processes.
    if refused || rt_policy(policy) || policy == SCHED_DEADLINE {
        return Err(Errno::EPERM);
    }
    if a.flags & (SCHED_FLAG_UTIL_CLAMP_MIN | SCHED_FLAG_UTIL_CLAMP_MAX) != 0 {
        let min = if a.flags & SCHED_FLAG_UTIL_CLAMP_MIN != 0 {
            a.util_min
        } else {
            0
        };
        let max = if a.flags & SCHED_FLAG_UTIL_CLAMP_MAX != 0 {
            a.util_max
        } else {
            1024
        };
        let bad = |v: u32| v != u32::MAX && v > 1024;
        if bad(min) || bad(max) || (min != u32::MAX && max != u32::MAX && min > max) {
            return Err(Errno::EINVAL);
        }
    }
    // With `KEEP_PARAMS` only reset-on-fork changes, as the kernel keeps policy and parameters.
    let new = if a.flags & SCHED_FLAG_KEEP_PARAMS != 0 {
        Sched {
            reset_on_fork: reset,
            ..cur
        }
    } else {
        Sched {
            policy,
            priority: 0,
            nice: if fair_policy(policy) {
                a.nice
            } else {
                cur.nice
            },
            reset_on_fork: reset,
            ioprio: cur.ioprio,
        }
    };
    store(&**ctx.kernel.host(), t, new);
    Ok(0)
}

/// `sched_setscheduler` and `sched_setparam`: a negative policy (not kept), a null parameter or a
/// negative PID `EINVAL`; the parameter is read before the thread is found.
fn set_with_param(ctx: &ThreadContext, policy: Option<i32>) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    let param = if policy.is_some() {
        ctx.arg(2)
    } else {
        ctx.arg(1)
    };
    if policy.is_some_and(|p| p < 0) || param == 0 || pid < 0 {
        return Err(Errno::EINVAL);
    }
    let mut b = [0u8; 4];
    read_bytes(ctx, param, &mut b)?;
    let priority = i32::from_le_bytes(b);
    let t = target(ctx, pid)?;
    let mut a = Attr {
        priority: priority as u32,
        nice: Sched::of(&t).nice,
        ..Attr::default()
    };
    a.policy = policy.map(|p| {
        let p = p as u32;
        if p & SCHED_RESET_ON_FORK != 0 {
            a.flags |= SCHED_FLAG_RESET_ON_FORK;
        }
        p & !SCHED_RESET_ON_FORK
    });
    set_scheduler(ctx, &t, a)
}

pub fn sched_setscheduler(ctx: &mut ThreadContext) -> SysResult<u64> {
    let policy = ctx.arg_i32(1);
    set_with_param(ctx, Some(policy))
}

pub fn sched_setparam(ctx: &mut ThreadContext) -> SysResult<u64> {
    set_with_param(ctx, None)
}

/// `sched_getscheduler`: the stored policy with the reset-on-fork flag.
pub fn sched_getscheduler(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    if pid < 0 {
        return Err(Errno::EINVAL);
    }
    let t = target(ctx, pid)?;
    let s = Sched::of(&t);
    let flag = if s.reset_on_fork {
        SCHED_RESET_ON_FORK
    } else {
        0
    };
    Ok(u64::from(s.policy | flag))
}

/// `sched_getparam`: the stored real-time priority, 0 for any other policy.
pub fn sched_getparam(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, param) = (ctx.arg_i32(0), ctx.arg(1));
    if param == 0 || pid < 0 {
        return Err(Errno::EINVAL);
    }
    let t = target(ctx, pid)?;
    let s = Sched::of(&t);
    let priority = if rt_policy(s.policy) { s.priority } else { 0 };
    write_bytes(ctx, param, &priority.to_le_bytes())?;
    Ok(0)
}

/// `sched_get_priority_max`: 99 for real-time, 0 for the others and for `SCHED_EXT`.
pub fn sched_get_priority_max(ctx: &mut ThreadContext) -> SysResult<u64> {
    match ctx.arg_i32(0) as u32 {
        SCHED_FIFO | SCHED_RR => Ok(99),
        SCHED_NORMAL | SCHED_BATCH | SCHED_IDLE | SCHED_DEADLINE | SCHED_EXT => Ok(0),
        _ => Err(Errno::EINVAL),
    }
}

/// `sched_get_priority_min`: 1 for real-time, 0 for the others and for `SCHED_EXT`.
pub fn sched_get_priority_min(ctx: &mut ThreadContext) -> SysResult<u64> {
    match ctx.arg_i32(0) as u32 {
        SCHED_FIFO | SCHED_RR => Ok(1),
        SCHED_NORMAL | SCHED_BATCH | SCHED_IDLE | SCHED_DEADLINE | SCHED_EXT => Ok(0),
        _ => Err(Errno::EINVAL),
    }
}

/// `sched_rr_get_interval`: the caller's sentry thread's interval; the target is only checked.
pub fn sched_rr_get_interval(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, tp) = (ctx.arg_i32(0), ctx.arg(1));
    if pid < 0 {
        return Err(Errno::EINVAL);
    }
    target(ctx, pid)?;
    let (s, ns) = ctx.kernel.host().rr_interval()?;
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&s.to_le_bytes());
    b[8..].copy_from_slice(&ns.to_le_bytes());
    write_bytes(ctx, tp, &b)?;
    Ok(0)
}

/// `sched_setaffinity`: the mask is read (cut to the guest's size, a shorter one zero-filled)
/// before the thread is found; another owner `EPERM`; the guest sets the mask of the target's
/// sentry thread.
pub fn sched_setaffinity(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, len, addr) = (ctx.arg_i32(0), ctx.arg_u32(1) as usize, ctx.arg(2));
    let host = Arc::clone(ctx.kernel.host());
    let size = host.cpu_mask_size().clamp(1, AFFINITY_MAX);
    let mut mask = vec![0u8; size];
    let n = len.min(size);
    read_bytes(ctx, addr, &mut mask[..n])?;
    let t = target(ctx, pid)?;
    if !owner_or_nice(ctx, &t) {
        return Err(Errno::EPERM);
    }
    let tid = host_tid(&*host, &t).ok_or(Errno::ESRCH)?;
    host.sched_setaffinity(tid, &mask)?;
    Ok(0)
}

/// `sched_getaffinity`: a size of 0 or not a multiple of 8 `EINVAL` before the thread is found;
/// at most 1,024 bytes; the guest's mask of the target's sentry thread; answers the bytes
/// written.
pub fn sched_getaffinity(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, len, addr) = (ctx.arg_i32(0), ctx.arg_u32(1) as usize, ctx.arg(2));
    if len == 0 || len % 8 != 0 {
        return Err(Errno::EINVAL);
    }
    let t = target(ctx, pid)?;
    let host = Arc::clone(ctx.kernel.host());
    let tid = host_tid(&*host, &t).ok_or(Errno::ESRCH)?;
    let mut mask = vec![0u8; len.min(AFFINITY_MAX)];
    let n = host.sched_getaffinity(tid, &mut mask)?;
    write_bytes(ctx, addr, &mask[..n])?;
    Ok(n as u64)
}

/// Reads a `struct sched_attr` as the kernel does: size 0 means 48; outside 48 to 4,096, or a
/// nonzero byte past 56, writes 56 into the size field and answers `E2BIG`; the utilization
/// clamps of a shorter structure `EINVAL`; the nice is clamped.
fn read_attr(ctx: &ThreadContext, addr: u64) -> SysResult<Attr> {
    let mut sb = [0u8; 4];
    read_bytes(ctx, addr, &mut sb)?;
    let mut size = u32::from_le_bytes(sb);
    if size == 0 {
        size = SCHED_ATTR_SIZE_VER0;
    }
    let too_big = |ctx: &ThreadContext| {
        write_bytes(ctx, addr, &SCHED_ATTR_SIZE.to_le_bytes())?;
        Err(Errno::E2BIG)
    };
    if !(SCHED_ATTR_SIZE_VER0..=SCHED_ATTR_MAX).contains(&size) {
        return too_big(ctx);
    }
    let mut b = vec![0u8; size as usize];
    read_bytes(ctx, addr, &mut b)?;
    if b.len() > SCHED_ATTR_SIZE as usize && b[SCHED_ATTR_SIZE as usize..].iter().any(|&x| x != 0) {
        return too_big(ctx);
    }
    b.resize(b.len().max(SCHED_ATTR_SIZE as usize), 0);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let u64_at = |i: usize| u64::from(u32_at(i)) | (u64::from(u32_at(i + 4)) << 32);
    let flags = u64_at(8);
    if flags & (SCHED_FLAG_UTIL_CLAMP_MIN | SCHED_FLAG_UTIL_CLAMP_MAX) != 0
        && size < SCHED_ATTR_SIZE
    {
        return Err(Errno::EINVAL);
    }
    Ok(Attr {
        policy: Some(u32_at(4)),
        flags,
        nice: (u32_at(16) as i32).clamp(-20, 19),
        priority: u32_at(20),
        runtime: u64_at(24),
        deadline: u64_at(32),
        period: u64_at(40),
        util_min: u32_at(48),
        util_max: u32_at(52),
    })
}

/// `sched_setattr`: a null structure, a negative PID or a flag `EINVAL`; the structure; a
/// negative policy `EINVAL`; `KEEP_POLICY` keeps the policy; the thread; `KEEP_PARAMS` keeps its
/// parameters; then the checks of a set.
pub fn sched_setattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, addr, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    if addr == 0 || pid < 0 || flags != 0 {
        return Err(Errno::EINVAL);
    }
    let mut a = read_attr(ctx, addr)?;
    if a.policy.is_some_and(|p| (p as i32) < 0) {
        return Err(Errno::EINVAL);
    }
    if a.flags & SCHED_FLAG_KEEP_POLICY != 0 {
        a.policy = None;
    }
    let t = target(ctx, pid)?;
    if a.flags & SCHED_FLAG_KEEP_PARAMS != 0 {
        let cur = Sched::of(&t);
        a.nice = cur.nice;
        a.priority = if rt_policy(cur.policy) {
            cur.priority
        } else {
            0
        };
    }
    set_scheduler(ctx, &t, a)
}

/// `sched_getattr`: a null address, a negative PID, a size outside 48 to 4,096 or a flag
/// `EINVAL`; the thread; the structure of 56 bytes with its size field `min(size, 56)`, and the
/// caller's bytes past it zeroed up to its size.
pub fn sched_getattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, addr, size, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2), ctx.arg_u32(3));
    if addr == 0
        || pid < 0
        || !(SCHED_ATTR_SIZE_VER0..=SCHED_ATTR_MAX).contains(&size)
        || flags != 0
    {
        return Err(Errno::EINVAL);
    }
    let t = target(ctx, pid)?;
    let s = Sched::of(&t);
    let mut b = vec![0u8; size.max(SCHED_ATTR_SIZE) as usize];
    let written = size.min(SCHED_ATTR_SIZE);
    b[0..4].copy_from_slice(&written.to_le_bytes());
    b[4..8].copy_from_slice(&s.policy.to_le_bytes());
    b[8..16].copy_from_slice(&u64::from(s.reset_on_fork).to_le_bytes());
    if rt_policy(s.policy) {
        b[20..24].copy_from_slice(&s.priority.to_le_bytes());
    } else {
        b[16..20].copy_from_slice(&s.nice.to_le_bytes());
    }
    b[52..56].copy_from_slice(&1024u32.to_le_bytes());
    write_bytes(ctx, addr, &b[..size as usize])?;
    Ok(0)
}

/// The threads `which` and `who` name for the I/O priority calls.
fn ioprio_targets(ctx: &ThreadContext, which: i32, who: i32) -> SysResult<Vec<Arc<Thread>>> {
    Ok(match which {
        IOPRIO_WHO_PROCESS => priority_targets(ctx, PRIO_PROCESS, who),
        IOPRIO_WHO_PGRP => priority_targets(ctx, PRIO_PGRP, who),
        IOPRIO_WHO_USER => priority_targets(ctx, PRIO_USER, who),
        _ => return Err(Errno::EINVAL),
    })
}

/// `ioprio_set`: the class and level first (the real-time class needs `CAP_SYS_ADMIN`, as no
/// tenant holds `CAP_SYS_NICE`); stored only; a target of another real user `EPERM`, which ends
/// the call.
pub fn ioprio_set(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, who, ioprio) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg_i32(2));
    let class = (ioprio as u32 >> IOPRIO_CLASS_SHIFT) & 7;
    let level = ioprio as u32 & 7;
    match class {
        IOPRIO_CLASS_RT => {
            if !ctx.thread.creds.get().has(CAP_SYS_ADMIN) {
                return Err(Errno::EPERM);
            }
        }
        IOPRIO_CLASS_BE | IOPRIO_CLASS_IDLE => {}
        IOPRIO_CLASS_NONE if level == 0 => {}
        _ => return Err(Errno::EINVAL),
    }
    let targets = ioprio_targets(ctx, which, who)?;
    if targets.is_empty() {
        return Err(Errno::ESRCH);
    }
    let me = ctx.thread.creds.get();
    let host = Arc::clone(ctx.kernel.host());
    for t in targets {
        let them = t.creds.get();
        if them.ruid != me.euid && them.ruid != me.ruid {
            return Err(Errno::EPERM);
        }
        let cur = Sched::of(&t);
        store(
            &*host,
            &t,
            Sched {
                ioprio: ioprio as u32 & 0xffff,
                ..cur
            },
        );
    }
    Ok(0)
}

/// `ioprio_get`: the best (lowest) of the targets' priorities.
pub fn ioprio_get(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, who) = (ctx.arg_i32(0), ctx.arg_i32(1));
    ioprio_targets(ctx, which, who)?
        .iter()
        .map(|t| u64::from(Sched::of(t).io_priority()))
        .min()
        .ok_or(Errno::ESRCH)
}

/// `getcpu`: always CPU 0 and node 0, at each pointer given; a fault of either `EFAULT`, after
/// both writes were tried.
pub fn getcpu(ctx: &mut ThreadContext) -> SysResult<u64> {
    let mut fault = false;
    for addr in [ctx.arg(0), ctx.arg(1)] {
        if addr != 0 {
            fault |= write_bytes(ctx, addr, &0u32.to_le_bytes()).is_err();
        }
    }
    if fault { Err(Errno::EFAULT) } else { Ok(0) }
}

#[cfg(test)]
#[path = "sched.test.rs"]
mod tests;
