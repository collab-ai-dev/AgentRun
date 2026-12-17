//! POSIX timers, the interval timers and `alarm`, the timer quota and the CPU tick.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use super::{
    CLOCK_MONOTONIC, CLOCK_PROCESS_CPUTIME_ID, CLOCK_THREAD_CPUTIME_ID, CPUCLOCK_FD,
    CPUCLOCK_PERTHREAD, CPUCLOCK_SCHED, CPUCLOCK_VIRT, CpuClock, KernelPart, TIMER_ABSTIME,
    clock_thread, ns_of, process_times, timespec,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::signals::{
    MARK_TIMER, SI_TIMER, SIGALRM, SIGKILL, SIGPROF, SIGVTALRM, SIGXCPU, SigInfo, queue_process,
    queue_thread, read_bytes, send_process, write_out,
};
use crate::sys::{CallTable, nr};
use crate::task::pending::SIGMAX;
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_CPU, RLIMIT_SIGPENDING};
use crate::task::{Process, Thread};

pub const ITIMER_REAL: i32 = 0;
pub const ITIMER_VIRTUAL: i32 = 1;
pub const ITIMER_PROF: i32 = 2;

/// POSIX timers of one process at most.
pub const MAX_TIMERS: usize = 4096;
/// The period of the CPU tick.
pub const TICK_NS: u64 = 4_000_000;

const SIGEV_SIGNAL: i32 = 0;
const SIGEV_NONE: i32 = 1;
const SIGEV_THREAD: i32 = 2;
const SIGEV_THREAD_ID: i32 = 4;

/// What a watcher key names.
#[derive(Clone, Debug)]
pub enum KeyTarget {
    /// A POSIX timer.
    Posix { process: Weak<Process>, id: i32 },
    /// A process's `ITIMER_REAL`.
    Real { process: Weak<Process> },
}

/// The CPU tick: its guest timer and the processes it watches.
#[derive(Debug, Default)]
pub(crate) struct Tick {
    host: Option<i32>,
    watched: Vec<Weak<Process>>,
}

/// A timer on a CPU clock that the tick runs: its next expiry (0: disarmed) and its interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimer {
    pub next: u64,
    pub interval: u64,
}

impl CpuTimer {
    /// The expiry at clock time `now`: nothing while disarmed or before `next`; a one-shot
    /// timer disarms and reports 0 missed; a periodic one reports the missed expirations and
    /// moves `next` with saturating arithmetic.
    pub fn expire(&mut self, now: u64) -> Option<i32> {
        if self.next == 0 || now < self.next {
            return None;
        }
        if self.interval == 0 {
            self.next = 0;
            return Some(0);
        }
        let missed = (now - self.next) / self.interval;
        self.next = self
            .next
            .saturating_add(missed.saturating_add(1).saturating_mul(self.interval));
        Some(missed.min(i32::MAX as u64) as i32)
    }

    /// The time left at `now` (at least 1 while armed) and the interval.
    fn left(&self, now: u64) -> (u64, u64) {
        if self.next == 0 {
            return (0, self.interval);
        }
        (self.next.saturating_sub(now).max(1), self.interval)
    }
}

/// The overrun state a timer shares with the take of its signal.
#[derive(Debug, Default)]
struct Shared {
    queued: AtomicBool,
    overrun: AtomicI32,
    last: AtomicI32,
}

#[derive(Debug)]
enum Kind {
    /// A guest timer of the watcher.
    Guest { host: i32, key: u64 },
    /// A CPU timer of the tick on the process's clock of `kind`.
    Cpu { kind: i32, timer: CpuTimer },
}

#[derive(Clone, Debug)]
struct Notify {
    none: bool,
    signo: u32,
    value: u64,
    thread: Option<Weak<Thread>>,
}

#[derive(Debug)]
struct PosixTimer {
    kind: Kind,
    notify: Notify,
    uid: u32,
    shared: Arc<Shared>,
}

/// A process's timers.
#[derive(Debug, Default)]
pub struct Timers {
    posix: BTreeMap<i32, PosixTimer>,
    next_id: i32,
    /// `ITIMER_REAL`: its guest timer and key, made at the first arming.
    real: Option<(i32, u64)>,
    virt: CpuTimer,
    prof: CpuTimer,
    /// The usage the tick read last.
    last_usage: Option<(u64, u64)>,
    /// The turn of the running threads a CPU itimer's signal goes to next.
    turn: usize,
}

impl Timers {
    /// The POSIX timers of the process.
    pub fn count(&self) -> usize {
        self.posix.len()
    }
}

pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::TIMER_CREATE, timer_create);
    table.handle(nr::TIMER_SETTIME, timer_settime);
    table.handle(nr::TIMER_GETTIME, timer_gettime);
    table.handle(nr::TIMER_GETOVERRUN, timer_getoverrun);
    table.handle(nr::TIMER_DELETE, timer_delete);
    table.handle(nr::SETITIMER, setitimer);
    table.handle(nr::GETITIMER, getitimer);
    table.handle(nr::ALARM, alarm);
}

/// Charges a timer to `uid`: `EAGAIN` at the limit.
fn charge(time: &KernelPart, uid: u32, limit: u64) -> SysResult<()> {
    let mut q = time.quota.lock();
    let n = q.entry(uid).or_insert(0);
    if *n >= limit {
        if *n == 0 {
            q.remove(&uid);
        }
        return Err(Errno::EAGAIN);
    }
    *n += 1;
    Ok(())
}

/// Gives a timer's charge back.
fn give_back(time: &KernelPart, uid: u32) {
    let mut q = time.quota.lock();
    if let Some(n) = q.get_mut(&uid) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            q.remove(&uid);
        }
    }
}

/// The four words of a guest timer's setting from nanoseconds.
fn spec(interval: u64, value: u64) -> [i64; 4] {
    let (is, ins) = timespec(interval);
    let (vs, vns) = timespec(value);
    [is, ins, vs, vns]
}

fn spec_bytes(w: [i64; 4]) -> [u8; 32] {
    let mut b = [0u8; 32];
    for (i, v) in w.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_ne_bytes());
    }
    b
}

/// The CPU time of a clock kind of the process.
fn process_clock(kernel: &Kernel, process: &Process, kind: i32) -> u64 {
    let (u, s) = process_times(kernel, process);
    if kind == CPUCLOCK_VIRT {
        u
    } else {
        u.saturating_add(s)
    }
}

/// What a `timer_create` clock makes.
enum Made {
    Guest(i32),
    Cpu(i32),
}

fn timer_clock(ctx: &ThreadContext, clock: i32) -> SysResult<Made> {
    match clock {
        0 | 1 | 7 | 8 | 9 | 11 => Ok(Made::Guest(clock)),
        CLOCK_PROCESS_CPUTIME_ID => Ok(Made::Cpu(CPUCLOCK_SCHED)),
        CLOCK_THREAD_CPUTIME_ID => {
            let tid = ctx.thread.host_tid();
            Ok(Made::Guest(super::host_thread_clock(tid)))
        }
        4..=6 => Err(Errno::EOPNOTSUPP),
        c if c < 0 => {
            let cc = CpuClock::decode(c);
            if cc.kind == CPUCLOCK_FD {
                return Err(Errno::EINVAL);
            }
            if cc.thread {
                let t = clock_thread(ctx, cc.id)?;
                let tid = t.host_tid();
                if tid <= 0 {
                    return Err(Errno::EINVAL);
                }
                return Ok(Made::Guest((!tid << 3) | CPUCLOCK_PERTHREAD | cc.kind));
            }
            let own = ctx.process.pidns().local_id(ctx.process.id());
            if cc.id != 0 && Some(cc.id) != own {
                return Err(Errno::EINVAL);
            }
            Ok(Made::Cpu(cc.kind))
        }
        _ => Err(Errno::EINVAL),
    }
}

fn sigevent_notify(ctx: &ThreadContext, sev: &[u8; 64]) -> SysResult<Notify> {
    let word = |at: usize| i32::from_ne_bytes([sev[at], sev[at + 1], sev[at + 2], sev[at + 3]]);
    let mut v = [0u8; 8];
    v.copy_from_slice(&sev[0..8]);
    let value = u64::from_ne_bytes(v);
    let (signo, how, tid) = (word(8), word(12), word(16));
    let mut n = Notify {
        none: false,
        signo: signo as u32,
        value,
        thread: None,
    };
    match how {
        SIGEV_SIGNAL | SIGEV_THREAD => {}
        SIGEV_NONE => n.none = true,
        SIGEV_THREAD_ID => {
            let global = ctx.process.pidns().global_id(tid).ok_or(Errno::EINVAL)?;
            let t = ctx
                .process
                .threads()
                .into_iter()
                .find(|t| t.id() == global)
                .ok_or(Errno::EINVAL)?;
            n.thread = Some(Arc::downgrade(&t));
        }
        _ => return Err(Errno::EINVAL),
    }
    if !n.none && !(1..=SIGMAX as i32).contains(&signo) {
        return Err(Errno::EINVAL);
    }
    Ok(n)
}

/// `timer_create(clock, sevp, timerid)`.
fn timer_create(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (clock, sevp, idp) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let sev = if sevp != 0 {
        let mut b = [0u8; 64];
        read_bytes(ctx, sevp, &mut b)?;
        Some(b)
    } else {
        None
    };
    let made = timer_clock(ctx, clock)?;
    let uid = ctx.creds().ruid;
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_SIGPENDING).soft;
    let kernel = Arc::clone(&ctx.kernel);
    charge(&kernel.time, uid, limit)?;
    let made_timer = create(ctx, made, sev.as_ref(), uid);
    let id = match made_timer {
        Ok(id) => id,
        Err(e) => {
            give_back(&kernel.time, uid);
            return Err(e);
        }
    };
    if ctx.space.write(idp, &id.to_ne_bytes()).is_err() {
        delete(&kernel, &ctx.process, id);
        return Err(Errno::EFAULT);
    }
    Ok(0)
}

fn create(ctx: &ThreadContext, made: Made, sev: Option<&[u8; 64]>, uid: u32) -> SysResult<i32> {
    let mut notify = match sev {
        Some(s) => sigevent_notify(ctx, s)?,
        None => Notify {
            none: false,
            signo: SIGALRM,
            value: 0,
            thread: None,
        },
    };
    if matches!(made, Made::Guest(_)) {
        ctx.kernel.signals.watcher.ensure(&ctx.kernel)?;
    }
    let host = ctx.kernel.host();
    let mut t = ctx.process.time.timers.lock();
    if t.posix.len() >= MAX_TIMERS {
        return Err(Errno::EAGAIN);
    }
    let mut id = t.next_id;
    while t.posix.contains_key(&id) {
        id = if id == i32::MAX { 0 } else { id + 1 };
    }
    t.next_id = if id == i32::MAX { 0 } else { id + 1 };
    if sev.is_none() {
        notify.value = id as u64;
    }
    let kind = match made {
        Made::Cpu(kind) => Kind::Cpu {
            kind,
            timer: CpuTimer::default(),
        },
        Made::Guest(clock) => {
            let key = ctx.kernel.time.keys.lock().add(KeyTarget::Posix {
                process: Arc::downgrade(&ctx.process),
                id,
            });
            match host.timer_create(clock, key) {
                Ok(h) => Kind::Guest { host: h, key },
                Err(e) => {
                    ctx.kernel.time.keys.lock().remove(key);
                    return Err(e);
                }
            }
        }
    };
    t.posix.insert(
        id,
        PosixTimer {
            kind,
            notify,
            uid,
            shared: Arc::new(Shared::default()),
        },
    );
    Ok(id)
}

/// Ends one timer: its guest timer, its key, its charge.
fn delete(kernel: &Kernel, process: &Process, id: i32) -> bool {
    let removed = process.time.timers.lock().posix.remove(&id);
    let Some(pt) = removed else {
        return false;
    };
    if let Kind::Guest { host, key } = pt.kind {
        kernel.host().timer_delete(host);
        kernel.time.keys.lock().remove(key);
    }
    give_back(&kernel.time, pt.uid);
    true
}

/// Reads a `struct itimerspec`, both times valid: `(interval, value)` in nanoseconds.
fn read_itimerspec(ctx: &ThreadContext, addr: u64) -> SysResult<(u64, u64)> {
    let (interval, value) = crate::signals::read_itimerspec(ctx, addr)?;
    Ok((ns_of(interval), ns_of(value)))
}

/// `timer_settime(id, flags, new, old)`.
fn timer_settime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (id, flags, new, old) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg(2), ctx.arg(3));
    if new == 0 {
        return Err(Errno::EINVAL);
    }
    let (interval, value) = read_itimerspec(ctx, new)?;
    let cpu_kind = {
        let t = ctx.process.time.timers.lock();
        match t.posix.get(&id).map(|pt| &pt.kind) {
            None => return Err(Errno::EINVAL),
            Some(Kind::Cpu { kind, .. }) => Some(*kind),
            Some(Kind::Guest { .. }) => None,
        }
    };
    let before = match cpu_kind {
        None => {
            let h = match ctx
                .process
                .time
                .timers
                .lock()
                .posix
                .get(&id)
                .map(|pt| &pt.kind)
            {
                Some(Kind::Guest { host, .. }) => *host,
                _ => return Err(Errno::EINVAL),
            };
            ctx.host()
                .timer_settime(h, flags & TIMER_ABSTIME, spec(interval, value))?
        }
        Some(kind) => {
            let base = process_clock(&ctx.kernel, &ctx.process, kind);
            let armed = {
                let mut t = ctx.process.time.timers.lock();
                let Some(PosixTimer {
                    kind: Kind::Cpu { timer, .. },
                    ..
                }) = t.posix.get_mut(&id)
                else {
                    return Err(Errno::EINVAL);
                };
                let (left, ival) = timer.left(base);
                timer.interval = interval;
                timer.next = if value == 0 {
                    0
                } else if flags & TIMER_ABSTIME != 0 {
                    value.max(1)
                } else {
                    base.saturating_add(value)
                };
                let armed = timer.next != 0;
                (spec(ival, left), armed)
            };
            if armed.1 {
                watch_cpu(&ctx.kernel, &ctx.process);
            }
            armed.0
        }
    };
    if old != 0 {
        write_out(ctx, old, &spec_bytes(before))?;
    }
    Ok(0)
}

/// `timer_gettime(id, cur)`.
fn timer_gettime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (id, cur) = (ctx.arg_i32(0), ctx.arg(1));
    let kind = {
        let t = ctx.process.time.timers.lock();
        match t.posix.get(&id).map(|pt| &pt.kind) {
            None => return Err(Errno::EINVAL),
            Some(Kind::Guest { host, .. }) => Err(*host),
            Some(Kind::Cpu { kind, .. }) => Ok(*kind),
        }
    };
    let setting = match kind {
        Err(host) => ctx.host().timer_gettime(host)?,
        Ok(kind) => {
            let now = process_clock(&ctx.kernel, &ctx.process, kind);
            let t = ctx.process.time.timers.lock();
            match t.posix.get(&id).map(|pt| &pt.kind) {
                Some(Kind::Cpu { timer, .. }) => {
                    let (left, interval) = timer.left(now);
                    spec(interval, left)
                }
                _ => return Err(Errno::EINVAL),
            }
        }
    };
    write_out(ctx, cur, &spec_bytes(setting))?;
    Ok(0)
}

/// `timer_getoverrun(id)`.
fn timer_getoverrun(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let t = ctx.process.time.timers.lock();
    let pt = t.posix.get(&id).ok_or(Errno::EINVAL)?;
    Ok(pt.shared.last.load(Ordering::SeqCst) as u32 as u64)
}

/// `timer_delete(id)`.
fn timer_delete(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    if !delete(&ctx.kernel, &ctx.process, id) {
        return Err(Errno::EINVAL);
    }
    Ok(0)
}

/// The take of a timer's signal: the overrun goes into the siginfo, resets, and is kept for
/// `timer_getoverrun`.
pub fn timer_taken(ctx: &ThreadContext, info: &mut SigInfo) {
    let shared = {
        let t = ctx.process.time.timers.lock();
        t.posix.get(&info.timer).map(|pt| Arc::clone(&pt.shared))
    };
    if let Some(s) = shared {
        s.queued.store(false, Ordering::SeqCst);
        let o = s.overrun.swap(0, Ordering::SeqCst);
        s.last.store(o, Ordering::SeqCst);
        info.overrun = o;
    }
}

/// A POSIX timer fired with `missed` expirations: a signal still queued grows its overrun by
/// the missed count plus 1; otherwise the overrun is the missed count and the signal queues with
/// the **timer** mark. A timer whose target thread ended fires nothing.
fn fire_posix(kernel: &Kernel, process: &Arc<Process>, id: i32, missed: i32) {
    let found = {
        let t = process.time.timers.lock();
        t.posix
            .get(&id)
            .map(|pt| (Arc::clone(&pt.shared), pt.notify.clone()))
    };
    let Some((shared, notify)) = found else {
        return;
    };
    if notify.none {
        return;
    }
    if shared.queued.load(Ordering::SeqCst) {
        let add = missed.saturating_add(1);
        let _ = shared
            .overrun
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |o| {
                Some(o.saturating_add(add))
            });
        return;
    }
    shared.overrun.store(missed, Ordering::SeqCst);
    shared.queued.store(true, Ordering::SeqCst);
    let mut info = SigInfo::sent(notify.signo, SI_TIMER, 0, 0);
    info.timer = id;
    info.value = notify.value;
    info.marks = MARK_TIMER;
    let sent = match notify.thread {
        Some(w) => match w.upgrade() {
            Some(t) if t.alive() => queue_thread(kernel, process, &t, info, true),
            _ => Ok(false),
        },
        None => queue_process(kernel, process, info, true),
    };
    // A signal that was dropped (an ignored one) leaves the timer free to fire again.
    if !matches!(sent, Ok(true)) {
        shared.queued.store(false, Ordering::SeqCst);
    }
}

/// A watcher key fired: key 0 is the tick; another fires its timer with the overrun.
pub fn fire(kernel: &Arc<Kernel>, key: u64, overrun: i32) {
    if key == 0 {
        tick(kernel);
        return;
    }
    let target = kernel.time.keys.lock().get(key);
    match target {
        Some(KeyTarget::Posix { process, id }) => {
            if let Some(p) = process.upgrade() {
                fire_posix(kernel, &p, id, overrun);
            }
        }
        Some(KeyTarget::Real { process }) => {
            if let Some(p) = process.upgrade() {
                let _ = send_process(kernel, &p, SigInfo::kernel(SIGALRM), false);
            }
        }
        None => {}
    }
}

/// Puts the process on the CPU tick, arming the tick at the first watch. A process is watched
/// while it has a CPU POSIX timer, a CPU interval timer or a finite `RLIMIT_CPU`.
pub fn watch_cpu(kernel: &Arc<Kernel>, process: &Arc<Process>) {
    if kernel.signals.watcher.ensure(kernel).is_err() {
        return;
    }
    let mut tick = kernel.time.tick.lock();
    let weak = Arc::downgrade(process);
    if !tick.watched.iter().any(|w| Weak::ptr_eq(w, &weak)) {
        tick.watched.push(weak);
    }
    if tick.host.is_none() {
        let host = kernel.host();
        if let Ok(id) = host.timer_create(CLOCK_MONOTONIC, 0) {
            let _ = host.timer_settime(id, 0, spec(TICK_NS, TICK_NS));
            tick.host = Some(id);
        }
    }
}

fn has_cpu_work(process: &Process) -> bool {
    let limit = process.state.lock().rlimits.get(RLIMIT_CPU).soft;
    let t = process.time.timers.lock();
    limit != RLIM_INFINITY
        || t.virt.next != 0
        || t.prof.next != 0
        || t.posix
            .values()
            .any(|pt| matches!(pt.kind, Kind::Cpu { timer, .. } if timer.next != 0))
}

/// One tick: each watched process fires its expired CPU timers and its CPU limit; a zombie, or a
/// process with nothing left to watch, leaves the watch; with none left the tick disarms.
fn tick(kernel: &Arc<Kernel>) {
    let watched = kernel.time.tick.lock().watched.clone();
    let mut gone = Vec::new();
    for w in &watched {
        let Some(p) = w.upgrade() else {
            gone.push(w.clone());
            continue;
        };
        if p.state.lock().zombie.is_some() || !has_cpu_work(&p) {
            gone.push(w.clone());
            continue;
        }
        tick_process(kernel, &p);
    }
    if gone.is_empty() {
        return;
    }
    let mut tick = kernel.time.tick.lock();
    tick.watched
        .retain(|w| !gone.iter().any(|g| Weak::ptr_eq(g, w)));
    if tick.watched.is_empty()
        && let Some(id) = tick.host.take()
    {
        kernel.host().timer_delete(id);
    }
}

/// The signal of a CPU itimer goes to a thread that spends the time, as the kernel's tick
/// signals the task it interrupts: in turn to a thread that runs in its application and does
/// not block it, else to the process.
fn send_cpu_signal(kernel: &Kernel, process: &Arc<Process>, signo: u32) {
    let running: Vec<Arc<Thread>> = process
        .threads()
        .into_iter()
        .filter(|t| {
            t.in_application()
                && t.signals.blocked.load(Ordering::SeqCst) & crate::task::pending::bit(signo) == 0
        })
        .collect();
    let info = SigInfo::kernel(signo);
    if running.is_empty() {
        let _ = send_process(kernel, process, info, false);
        return;
    }
    let turn = {
        let mut t = process.time.timers.lock();
        t.turn = t.turn.wrapping_add(1);
        t.turn
    };
    let _ = queue_thread(kernel, process, &running[turn % running.len()], info, false);
}

fn tick_process(kernel: &Kernel, process: &Arc<Process>) {
    // A tick fires only for a process that runs at it, as the kernel's tick looks at the task it
    // interrupts: a process blocked in a call since it last ran hears of its time when it runs.
    if !process.threads().iter().any(|t| t.in_application()) {
        return;
    }
    let (user, sys) = process_times(kernel, process);
    let total = user.saturating_add(sys);
    let mut sends = Vec::new();
    let mut posix = Vec::new();
    {
        let mut t = process.time.timers.lock();
        let first = t.last_usage.is_none();
        if t.last_usage == Some((user, sys)) {
            return;
        }
        t.last_usage = Some((user, sys));
        if first {
            return;
        }
        if t.virt.expire(user).is_some() {
            sends.push(SIGVTALRM);
        }
        if t.prof.expire(total).is_some() {
            sends.push(SIGPROF);
        }
        for (id, pt) in t.posix.iter_mut() {
            if let Kind::Cpu { kind, timer } = &mut pt.kind {
                let now = if *kind == CPUCLOCK_VIRT { user } else { total };
                if let Some(missed) = timer.expire(now) {
                    posix.push((*id, missed));
                }
            }
        }
    }
    for signo in sends {
        send_cpu_signal(kernel, process, signo);
    }
    for (id, missed) in posix {
        fire_posix(kernel, process, id, missed);
    }
    let secs = total / 1_000_000_000;
    let signo = {
        let mut s = process.state.lock();
        let lim = s.rlimits.get(RLIMIT_CPU);
        if lim.hard != RLIM_INFINITY && secs >= lim.hard {
            Some(SIGKILL)
        } else if lim.soft != RLIM_INFINITY && secs >= lim.soft {
            if lim.soft < lim.hard {
                let _ = s.rlimits.set(RLIMIT_CPU, lim.soft + 1, lim.hard);
            }
            Some(SIGXCPU)
        } else {
            None
        }
    };
    if let Some(signo) = signo {
        let _ = send_process(kernel, process, SigInfo::kernel(signo), false);
    }
}

/// An exec ends the POSIX timers and keeps the three interval timers.
pub fn exec_timers(kernel: &Kernel, process: &Process) {
    let ids: Vec<i32> = process.time.timers.lock().posix.keys().copied().collect();
    for id in ids {
        delete(kernel, process, id);
    }
}

/// The process's end drops every timer.
pub fn end_timers(kernel: &Kernel, process: &Process) {
    exec_timers(kernel, process);
    let real = process.time.timers.lock().real.take();
    if let Some((host, key)) = real {
        kernel.host().timer_delete(host);
        kernel.time.keys.lock().remove(key);
    }
}

/// Reads a `struct itimerval`: the value is checked, then the interval.
fn read_itimerval(ctx: &ThreadContext, addr: u64) -> SysResult<(u64, u64)> {
    let mut b = [0u8; 32];
    read_bytes(ctx, addr, &mut b)?;
    let w = |i: usize| {
        let mut x = [0u8; 8];
        x.copy_from_slice(&b[i * 8..i * 8 + 8]);
        i64::from_ne_bytes(x)
    };
    let check = |s: i64, us: i64| {
        if s < 0 || !(0..1_000_000).contains(&us) {
            Err(Errno::EINVAL)
        } else {
            Ok((s as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add(us as u64 * 1000))
        }
    };
    let value = check(w(2), w(3))?;
    let interval = check(w(0), w(1))?;
    Ok((interval, value))
}

/// The 32 bytes of a `struct itimerval` from nanoseconds, rounded up to microseconds.
fn itimerval_bytes(interval: u64, value: u64) -> [u8; 32] {
    let tv = |ns: u64| {
        let us = ns.div_ceil(1000);
        ((us / 1_000_000) as i64, (us % 1_000_000) as i64)
    };
    let (is, ius) = tv(interval);
    let (vs, vus) = tv(value);
    spec_bytes([is, ius, vs, vus])
}

fn ns_of_spec(w: [i64; 4]) -> (u64, u64) {
    let ns = |s: i64, n: i64| ns_of((s.max(0), n.max(0)));
    (ns(w[0], w[1]), ns(w[2], w[3]))
}

/// Sets an interval timer: answers the old `(interval, value)`.
fn set_itimer(ctx: &ThreadContext, which: i32, new: Option<(u64, u64)>) -> SysResult<(u64, u64)> {
    match which {
        ITIMER_REAL => {
            let disarm = new.is_none_or(|(_, v)| v == 0);
            if disarm && ctx.process.time.timers.lock().real.is_none() {
                return Ok((0, 0));
            }
            if !disarm {
                ctx.kernel.signals.watcher.ensure(&ctx.kernel)?;
            }
            let host = ctx.kernel.host();
            let mut t = ctx.process.time.timers.lock();
            let id = match t.real {
                Some((id, _)) => id,
                None => {
                    let key = ctx.kernel.time.keys.lock().add(KeyTarget::Real {
                        process: Arc::downgrade(&ctx.process),
                    });
                    match host.timer_create(CLOCK_MONOTONIC, key) {
                        Ok(id) => {
                            t.real = Some((id, key));
                            id
                        }
                        Err(e) => {
                            ctx.kernel.time.keys.lock().remove(key);
                            return Err(e);
                        }
                    }
                }
            };
            let (interval, value) = new.unwrap_or((0, 0));
            let old = host.timer_settime(id, 0, spec(interval, value))?;
            Ok(ns_of_spec(old))
        }
        ITIMER_VIRTUAL | ITIMER_PROF => {
            let (user, sys) = process_times(&ctx.kernel, &ctx.process);
            let now = if which == ITIMER_VIRTUAL {
                user
            } else {
                user.saturating_add(sys)
            };
            let (old, armed) = {
                let mut t = ctx.process.time.timers.lock();
                let timer = if which == ITIMER_VIRTUAL {
                    &mut t.virt
                } else {
                    &mut t.prof
                };
                let (left, ival) = timer.left(now);
                let (interval, value) = new.unwrap_or((0, 0));
                timer.interval = interval;
                timer.next = if value == 0 {
                    0
                } else {
                    now.saturating_add(value)
                };
                ((ival, left), timer.next != 0)
            };
            if armed {
                watch_cpu(&ctx.kernel, &ctx.process);
            }
            Ok(old)
        }
        _ => Err(Errno::EINVAL),
    }
}

/// An interval timer's setting: `(interval, value)`.
fn get_itimer(ctx: &ThreadContext, which: i32) -> SysResult<(u64, u64)> {
    match which {
        ITIMER_REAL => {
            let real = ctx.process.time.timers.lock().real;
            match real {
                None => Ok((0, 0)),
                Some((id, _)) => Ok(ns_of_spec(ctx.host().timer_gettime(id)?)),
            }
        }
        ITIMER_VIRTUAL | ITIMER_PROF => {
            let (user, sys) = process_times(&ctx.kernel, &ctx.process);
            let t = ctx.process.time.timers.lock();
            let (timer, now) = if which == ITIMER_VIRTUAL {
                (t.virt, user)
            } else {
                (t.prof, user.saturating_add(sys))
            };
            let (left, interval) = timer.left(now);
            Ok((interval, left))
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `setitimer(which, new, old)`.
fn setitimer(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, new, old) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let value = if new != 0 {
        Some(read_itimerval(ctx, new)?)
    } else {
        None
    };
    if !(ITIMER_REAL..=ITIMER_PROF).contains(&which) {
        return Err(Errno::EINVAL);
    }
    let before = set_itimer(ctx, which, value)?;
    if old != 0 {
        write_out(ctx, old, &itimerval_bytes(before.0, before.1))?;
    }
    Ok(0)
}

/// `getitimer(which, cur)`.
fn getitimer(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (which, cur) = (ctx.arg_i32(0), ctx.arg(1));
    let (interval, value) = get_itimer(ctx, which)?;
    write_out(ctx, cur, &itimerval_bytes(interval, value))?;
    Ok(0)
}

/// The seconds `alarm` answers for `left` nanoseconds: rounded up under a second, and for a
/// remainder of half a second or more.
pub const fn alarm_seconds(left: u64) -> u64 {
    if left == 0 {
        return 0;
    }
    let secs = left / 1_000_000_000;
    let rest = left % 1_000_000_000;
    if secs == 0 || rest >= 500_000_000 {
        secs + 1
    } else {
        secs
    }
}

/// `alarm(seconds)`: the whole unsigned 32-bit count.
fn alarm(ctx: &mut ThreadContext) -> SysResult<u64> {
    let secs = u64::from(ctx.arg_u32(0));
    let new = (secs > 0).then_some((0, secs * 1_000_000_000));
    let (_, left) = set_itimer(ctx, ITIMER_REAL, new)?;
    Ok(alarm_seconds(left))
}
