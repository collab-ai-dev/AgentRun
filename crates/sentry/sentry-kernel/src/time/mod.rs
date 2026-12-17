//! Time: clocks, sleeps, interval timers, POSIX timers, the CPU tick, usage.
//!
//! **Owner: step S6 (signals, time, futexes, ptrace).** It plugs in at [`register`] (the clock,
//! sleep, timer and usage calls) and its parts of the state objects (`kernel.time`: the watcher
//! keys, the timer quota, the CPU tick; `process.time`: the timers; `state.time`: the usage of
//! waited children). A sleep is a [`Thread::block_until`] with a [`Deadline`] of the slack form;
//! the timers' signals go through the watcher of `signals`. The hooks other subsystems call:
//! [`exec_timers`] (an exec drops the POSIX timers), [`end_timers`] (a process's end drops all),
//! [`watch_cpu`] (a finite `RLIMIT_CPU`), [`add_child_usage`] (a wait's reap).
//!
//! [`Thread::block_until`]: crate::task::Thread::block_until

mod timerfd;
mod timers;
mod usage;

use std::sync::Arc;

pub use timers::{
    ITIMER_PROF, ITIMER_REAL, ITIMER_VIRTUAL, KeyTarget, MAX_TIMERS, Timers, end_timers,
    exec_timers, fire, timer_taken, watch_cpu,
};
pub use usage::{add_child_usage, maxrss_kb, process_times, process_times_with};

use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, Host, SysResult};
use crate::signals::{read_bytes, write_out};
use crate::sys::{CallTable, nr};
use crate::task::Thread;
use crate::wait::{Deadline, WaitEnd, Watch};

pub(crate) use crate::signals::{ns_of, read_timespec};

pub const CLOCK_REALTIME: i32 = 0;
pub const CLOCK_MONOTONIC: i32 = 1;
pub const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;
pub const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
pub const CLOCK_MONOTONIC_RAW: i32 = 4;
pub const CLOCK_REALTIME_COARSE: i32 = 5;
pub const CLOCK_MONOTONIC_COARSE: i32 = 6;
pub const CLOCK_BOOTTIME: i32 = 7;
pub const CLOCK_REALTIME_ALARM: i32 = 8;
pub const CLOCK_BOOTTIME_ALARM: i32 = 9;
pub const CLOCK_TAI: i32 = 11;

pub const TIMER_ABSTIME: u32 = 1;

/// The capability an alarm clock's sleep needs.
const CAP_WAKE_ALARM: u32 = 35;

/// A CPU clock's kind: profiling (user + system), virtual (user), scheduling (run time).
pub const CPUCLOCK_PROF: i32 = 0;
pub const CPUCLOCK_VIRT: i32 = 1;
pub const CPUCLOCK_SCHED: i32 = 2;
/// A clock by descriptor.
pub const CPUCLOCK_FD: i32 = 3;
/// The bit of a thread's CPU clock.
pub const CPUCLOCK_PERTHREAD: i32 = 4;

/// The clock of a thread's CPU time on the host: scheduling time of host thread `tid`.
pub const fn host_thread_clock(tid: i32) -> i32 {
    (!tid << 3) | CPUCLOCK_PERTHREAD | CPUCLOCK_SCHED
}

/// A negative clock ID: the ID it names (0: the caller), whether a thread's, and its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuClock {
    pub id: i32,
    pub thread: bool,
    pub kind: i32,
}

impl CpuClock {
    pub const fn decode(clock: i32) -> CpuClock {
        CpuClock {
            id: !(clock >> 3),
            thread: clock & CPUCLOCK_PERTHREAD != 0,
            kind: clock & 3,
        }
    }
}

/// The sentry-wide part, `kernel.time`.
#[derive(Debug)]
pub struct KernelPart {
    /// The watcher keys of guest timers, from 1; key 0 is the tick.
    pub(crate) keys: Lock<Keys>,
    /// POSIX timers of each uid, shared by every user namespace; a user with none has no entry.
    pub(crate) quota: Lock<FastMap<u32, u64>>,
    /// The CPU tick.
    pub(crate) tick: Lock<timers::Tick>,
}

/// The table of watcher keys.
#[derive(Debug)]
pub(crate) struct Keys {
    next: u64,
    map: FastMap<u64, KeyTarget>,
}

impl Keys {
    pub(crate) fn add(&mut self, target: KeyTarget) -> u64 {
        let key = self.next;
        self.next += 1;
        self.map.insert(key, target);
        key
    }

    pub(crate) fn get(&self, key: u64) -> Option<KeyTarget> {
        self.map.get(&key).cloned()
    }

    pub(crate) fn remove(&mut self, key: u64) {
        self.map.remove(&key);
    }
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart {
            keys: Lock::with_class(
                Keys {
                    next: 1,
                    map: fast_map(),
                },
                "time::keys",
            ),
            quota: Lock::with_class(fast_map(), "time::quota"),
            tick: Lock::with_class(timers::Tick::default(), "time::tick"),
        })
    }

    /// The POSIX timers `uid` holds.
    #[track_caller]
    pub fn timers_of(&self, uid: u32) -> u64 {
        self.quota.lock().get(&uid).copied().unwrap_or(0)
    }
}

/// The process's part, `process.time`.
#[derive(Debug)]
pub struct ProcessPart {
    /// The timers, the interval timers and the tick's state.
    pub timers: Lock<Timers>,
}

impl Default for ProcessPart {
    fn default() -> ProcessPart {
        ProcessPart {
            timers: Lock::with_class(Timers::default(), "time::timers"),
        }
    }
}

/// The part under the process's state lock, `state.time`: the usage of waited children.
#[derive(Debug, Default)]
pub struct StatePart {
    pub children_user_ns: u64,
    pub children_sys_ns: u64,
    pub children_maxrss_kb: u64,
    /// The voluntary and involuntary context switches of waited children.
    pub children_switches: [u64; 2],
}

/// The thread's part, `thread.time`.
#[derive(Debug, Default)]
pub struct ThreadPart {}

/// The context's part, `ctx.time`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// Registers the clock, sleep, timer and usage calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::CLOCK_GETTIME, clock_gettime);
    table.handle(nr::CLOCK_GETRES, clock_getres);
    table.handle(nr::CLOCK_NANOSLEEP, clock_nanosleep);
    table.handle(nr::NANOSLEEP, nanosleep);
    table.handle(nr::GETTIMEOFDAY, gettimeofday);
    table.handle(nr::TIME, time);
    table.refuse(nr::SETTIMEOFDAY, Errno::EPERM);
    table.refuse(nr::CLOCK_SETTIME, Errno::EPERM);
    table.handle(nr::ADJTIMEX, adjtimex);
    table.handle(nr::CLOCK_ADJTIME, clock_adjtime);
    timers::register(table);
    timerfd::register(table);
    usage::register(table);
}

/// Seconds and nanoseconds of `ns`.
pub const fn timespec(ns: u64) -> (i64, i64) {
    ((ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64)
}

/// The 16 bytes of a timespec.
pub fn timespec_bytes(t: (i64, i64)) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..8].copy_from_slice(&t.0.to_ne_bytes());
    b[8..16].copy_from_slice(&t.1.to_ne_bytes());
    b
}

/// A guest clock in nanoseconds.
fn guest_ns(ctx: &ThreadContext, clock: i32) -> SysResult<u64> {
    let t = ctx.host().clock_gettime(clock as u32)?;
    Ok(ns_of((t.0.max(0), t.1.max(0))))
}

/// The thread of a thread CPU clock's ID: 0 is the caller; others must be threads of the
/// caller's process.
fn clock_thread(ctx: &ThreadContext, id: i32) -> SysResult<Arc<Thread>> {
    if id == 0 {
        return Ok(Arc::clone(&ctx.thread));
    }
    let global = ctx.process.pidns().global_id(id).ok_or(Errno::EINVAL)?;
    ctx.process
        .threads()
        .into_iter()
        .find(|t| t.id() == global)
        .ok_or(Errno::EINVAL)
}

/// The process a process CPU clock names: 0 is the caller's; any process it can name.
fn clock_process(ctx: &ThreadContext, id: i32) -> SysResult<Arc<crate::task::Process>> {
    if id == 0 {
        return Ok(Arc::clone(&ctx.process));
    }
    let global = ctx.process.pidns().global_id(id).ok_or(Errno::EINVAL)?;
    let p = ctx.kernel.table.lock().process(global).cloned();
    p.ok_or(Errno::EINVAL)
}

/// A thread's CPU time of `kind`.
fn thread_cpu(ctx: &ThreadContext, thread: &Thread, kind: i32) -> SysResult<u64> {
    if kind == CPUCLOCK_SCHED {
        return thread.runtime(&**ctx.host());
    }
    let (user, sys) = thread.cpu_times(&**ctx.host())?;
    Ok(match kind {
        CPUCLOCK_VIRT => user,
        _ => user.saturating_add(sys),
    })
}

/// The read of a CPU clock (negative, or `CLOCK_PROCESS_CPUTIME_ID`, `CLOCK_THREAD_CPUTIME_ID`).
fn cpu_clock_ns(ctx: &ThreadContext, clock: i32) -> SysResult<u64> {
    match clock {
        CLOCK_PROCESS_CPUTIME_ID => Ok(usage::process_runtime(&ctx.kernel, &ctx.process)),
        CLOCK_THREAD_CPUTIME_ID => thread_cpu(ctx, &ctx.thread, CPUCLOCK_SCHED),
        c if c < 0 => {
            let cc = CpuClock::decode(c);
            if cc.kind == CPUCLOCK_FD {
                return Err(Errno::EINVAL);
            }
            if cc.thread {
                let t = clock_thread(ctx, cc.id)?;
                thread_cpu(ctx, &t, cc.kind)
            } else {
                let p = clock_process(ctx, cc.id)?;
                if cc.kind == CPUCLOCK_SCHED {
                    return Ok(usage::process_runtime(&ctx.kernel, &p));
                }
                let (u, s) = process_times(&ctx.kernel, &p);
                Ok(if cc.kind == CPUCLOCK_VIRT {
                    u
                } else {
                    u.saturating_add(s)
                })
            }
        }
        _ => Err(Errno::EINVAL),
    }
}

/// Whether `clock` is one of the guest's: 0, 1, 4 to 9 and 11.
const fn guest_clock(clock: i32) -> bool {
    matches!(clock, 0 | 1 | 4..=9 | 11)
}

/// `clock_gettime(clock, tp)`.
fn clock_gettime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (clock, tp) = (ctx.arg_i32(0), ctx.arg(1));
    let t = if guest_clock(clock) {
        ctx.host().clock_gettime(clock as u32)?
    } else {
        timespec(cpu_clock_ns(ctx, clock)?)
    };
    write_out(ctx, tp, &timespec_bytes(t))?;
    Ok(0)
}

/// `clock_getres(clock, res)`.
fn clock_getres(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (clock, res) = (ctx.arg_i32(0), ctx.arg(1));
    let t = if guest_clock(clock) {
        ctx.host().clock_getres(clock)?
    } else {
        cpu_clock_ns(ctx, clock)?;
        (0, 1)
    };
    if res != 0 {
        write_out(ctx, res, &timespec_bytes(t))?;
    }
    Ok(0)
}

/// `gettimeofday(tv, tz)`.
fn gettimeofday(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tv, tz) = (ctx.arg(0), ctx.arg(1));
    if tv != 0 {
        let (s, ns) = ctx.host().clock_gettime(CLOCK_REALTIME as u32)?;
        write_out(ctx, tv, &timespec_bytes((s, ns / 1000)))?;
    }
    if tz != 0 {
        write_out(ctx, tz, &[0u8; 8])?;
    }
    Ok(0)
}

/// `time(tloc)`.
fn time(ctx: &mut ThreadContext) -> SysResult<u64> {
    let tloc = ctx.arg(0);
    let (s, _) = ctx.host().clock_gettime(CLOCK_REALTIME as u32)?;
    if tloc != 0 {
        write_out(ctx, tloc, &s.to_ne_bytes())?;
    }
    Ok(s as u64)
}

/// Sleeps until the monotonic `at_ns` with the slack: answers whether the sleep ended by its time
/// (false: an interrupt).
fn sleep_until(ctx: &ThreadContext, at_ns: u64, slack: bool) -> Result<(), WaitEnd> {
    let deadline = Deadline { at_ns, slack };
    match ctx.thread.block_until(
        ctx.kernel.host(),
        Some(deadline),
        Watch::Park,
        |_| None::<()>,
    ) {
        Err(WaitEnd::Timeout) => Ok(()),
        Err(e) => Err(e),
        Ok(()) => Ok(()),
    }
}

/// An interrupted relative sleep: the time left is written first when the address is not 0 (a
/// fault answers `EFAULT` with no restart); with no time left the call answers 0; else
/// `ERESTART_RESTARTBLOCK` with a block of the deadline and the address.
fn interrupted_relative(ctx: &mut ThreadContext, at_ns: u64, rem: u64) -> SysResult<u64> {
    let left = at_ns.saturating_sub(ctx.kernel.now_ns());
    if left == 0 {
        return Ok(0);
    }
    if rem != 0 {
        ctx.space
            .write(rem, &timespec_bytes(timespec(left)))
            .map_err(|_| Errno::EFAULT)?;
    }
    crate::signals::set_restart(ctx, resume_sleep, [at_ns, rem, 0, 0, 0, 0]);
    Err(Errno::ERESTART_RESTARTBLOCK)
}

/// A relative sleep on the monotonic clock until `at_ns`.
fn relative_sleep(ctx: &mut ThreadContext, at_ns: u64, rem: u64, slack: bool) -> SysResult<u64> {
    match sleep_until(ctx, at_ns, slack) {
        Ok(()) => Ok(0),
        Err(WaitEnd::Interrupted) => interrupted_relative(ctx, at_ns, rem),
        Err(WaitEnd::Error(e)) => Err(e),
        Err(WaitEnd::Timeout) => Ok(0),
    }
}

/// The restart of a relative sleep: the rest until its deadline.
fn resume_sleep(ctx: &mut ThreadContext, args: [u64; 6]) -> SysResult<u64> {
    relative_sleep(ctx, args[0], args[1], true)
}

/// `nanosleep(req, rem)`.
fn nanosleep(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (req, rem) = (ctx.arg(0), ctx.arg(1));
    let t = read_timespec(ctx, req)?;
    let at = ctx.kernel.now_ns().saturating_add(ns_of(t));
    relative_sleep(ctx, at, rem, true)
}

/// Step 1 of `clock_nanosleep`: the clock exists and can sleep.
fn sleep_clock_check(clock: i32) -> SysResult<()> {
    match clock {
        c if c < 0 && c & 7 == 3 => Err(Errno::EOPNOTSUPP),
        c if c < 0 => Ok(()),
        3..=6 => Err(Errno::EOPNOTSUPP),
        0..=2 | 7..=9 | 11 => Ok(()),
        _ => Err(Errno::EINVAL),
    }
}

/// `clock_nanosleep(clock, flags, req, rem)`.
fn clock_nanosleep(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (clock, flags, req, rem) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg(2), ctx.arg(3));
    sleep_clock_check(clock)?;
    let value = ns_of(read_timespec(ctx, req)?);
    let abs = flags & TIMER_ABSTIME != 0;
    let mut base = clock;
    if clock == CLOCK_REALTIME_ALARM || clock == CLOCK_BOOTTIME_ALARM {
        ctx.host()
            .clock_getres(clock)
            .map_err(|_| Errno::EOPNOTSUPP)?;
        if flags & !TIMER_ABSTIME != 0 {
            return Err(Errno::EINVAL);
        }
        if !ctx.creds().has(CAP_WAKE_ALARM) {
            return Err(Errno::EPERM);
        }
        base = if clock == CLOCK_REALTIME_ALARM {
            CLOCK_REALTIME
        } else {
            CLOCK_BOOTTIME
        };
    }
    if base < 0 || base == CLOCK_PROCESS_CPUTIME_ID {
        if base < 0 {
            let cc = CpuClock::decode(base);
            if cc.thread {
                let t = clock_thread(ctx, cc.id).map_err(|_| Errno::EINVAL)?;
                if Arc::ptr_eq(&t, &ctx.thread) {
                    return Err(Errno::EINVAL);
                }
            }
        }
        cpu_clock_ns(ctx, base).map_err(|_| Errno::EINVAL)?;
        return cpu_sleep(ctx, base, value, abs, rem);
    }
    let now = ctx.kernel.now_ns();
    if !abs {
        return relative_sleep(ctx, now.saturating_add(value), rem, true);
    }
    let at = if base == CLOCK_MONOTONIC {
        value
    } else {
        let clock_now = guest_ns(ctx, base)?;
        now.saturating_add(value.saturating_sub(clock_now))
    };
    match sleep_until(ctx, at, true) {
        Ok(()) | Err(WaitEnd::Timeout) => Ok(0),
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTNOHAND),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

/// A sleep on a CPU clock: read the clock; at or past its end answer 0; else wait the remaining
/// amount of wall time and read again. A relative one restarts as the piece it was in; an
/// absolute one as itself.
fn cpu_sleep(
    ctx: &mut ThreadContext,
    clock: i32,
    value: u64,
    abs: bool,
    rem: u64,
) -> SysResult<u64> {
    let start = cpu_clock_ns(ctx, clock).map_err(|_| Errno::EINVAL)?;
    let end = if abs {
        value
    } else {
        start.saturating_add(value)
    };
    loop {
        let now = cpu_clock_ns(ctx, clock).map_err(|_| Errno::EINVAL)?;
        if now >= end {
            return Ok(0);
        }
        let piece = ctx.kernel.now_ns().saturating_add(end - now);
        match sleep_until(ctx, piece, false) {
            Ok(()) | Err(WaitEnd::Timeout) => {}
            Err(WaitEnd::Interrupted) if abs => return Err(Errno::ERESTARTNOHAND),
            Err(WaitEnd::Interrupted) => return interrupted_relative(ctx, piece, rem),
            Err(WaitEnd::Error(e)) => return Err(e),
        }
    }
}

const ADJ_OFFSET_SINGLESHOT: u32 = 0x0001;
const ADJ_OFFSET_READONLY: u32 = 0x2000;
const ADJ_ADJTIME: u32 = 0x8000;

/// `adjtimex(buf)`: reads only; a change answers `EPERM`.
fn adjtimex(ctx: &mut ThreadContext) -> SysResult<u64> {
    let buf = ctx.arg(0);
    adjtimex_at(ctx, buf)
}

fn adjtimex_at(ctx: &mut ThreadContext, buf: u64) -> SysResult<u64> {
    let mut record = [0u8; 208];
    read_bytes(ctx, buf, &mut record)?;
    let modes = u32::from_ne_bytes([record[0], record[1], record[2], record[3]]);
    if modes & ADJ_ADJTIME != 0 {
        if modes & ADJ_OFFSET_SINGLESHOT == 0 {
            return Err(Errno::EINVAL);
        }
        if modes & ADJ_OFFSET_READONLY == 0 {
            return Err(Errno::EPERM);
        }
    } else if modes != 0 {
        return Err(Errno::EPERM);
    }
    let state = ctx.host().adjtimex(&mut record)?;
    write_out(ctx, buf, &record)?;
    Ok(state as u32 as u64)
}

/// `clock_adjtime(clock, buf)`.
fn clock_adjtime(ctx: &mut ThreadContext) -> SysResult<u64> {
    match ctx.arg_i32(0) {
        CLOCK_REALTIME => {
            let buf = ctx.arg(1);
            adjtimex_at(ctx, buf)
        }
        1..=9 | 11 => Err(Errno::EOPNOTSUPP),
        _ => Err(Errno::EINVAL),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
