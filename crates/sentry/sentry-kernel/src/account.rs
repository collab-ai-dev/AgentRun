//! Accounting: exit counts, a thread's I/O, the call metrics, and CPU time that never goes back.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::platform::{Errno, Host, SysResult};
use crate::sys::nr;
use crate::task::Thread;
use crate::task::thread::CpuKept;

/// A thread's exit count is added to the total once in this many system call exits.
pub const BATCH: u32 = 256;
/// Counted call numbers; numbers from 511 up share the last slot.
pub const CALL_SLOTS: usize = 512;
/// Latency buckets: bucket 0 below 2^8 cycles, bucket i below 2^(8+i), bucket 17 unbounded.
pub const BUCKETS: usize = 18;
/// The metrics switch of the call counts.
pub const SWITCH_CALLS: u8 = 1;
/// The metrics switch of the dispatch latency.
pub const SWITCH_LATENCY: u8 = 2;

/// The kinds of exits counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitKind {
    Syscall = 0,
    Fault = 1,
    Exception = 2,
    Signal = 3,
    Kick = 4,
}

impl ExitKind {
    pub const ALL: [ExitKind; 5] = [
        ExitKind::Syscall,
        ExitKind::Fault,
        ExitKind::Exception,
        ExitKind::Signal,
        ExitKind::Kick,
    ];

    /// The `reason` label of the metrics.
    pub const fn name(self) -> &'static str {
        match self {
            ExitKind::Syscall => "syscall",
            ExitKind::Fault => "fault",
            ExitKind::Exception => "exception",
            ExitKind::Signal => "signal",
            ExitKind::Kick => "kick",
        }
    }
}

/// The latency bucket of a dispatch of `cycles`.
pub const fn bucket(cycles: u64) -> usize {
    if cycles < 256 {
        return 0;
    }
    let bits = (64 - cycles.leading_zeros()) as usize;
    let b = bits - 8;
    if b > BUCKETS - 1 { BUCKETS - 1 } else { b }
}

/// The slot of call `nr`.
pub fn call_slot(nr: u64) -> usize {
    usize::try_from(nr).map_or(CALL_SLOTS - 1, |n| n.min(CALL_SLOTS - 1))
}

/// The sentry-wide totals of the call metrics. Counts stay after a switch is turned off.
#[derive(Debug)]
pub struct CallTotals {
    pub calls: Box<[AtomicU64]>,
    pub buckets: [AtomicU64; BUCKETS],
    pub cycles_sum: AtomicU64,
    pub count: AtomicU64,
    /// "calls" (1) and "latency" (2), off at start.
    pub switches: AtomicU8,
}

impl Default for CallTotals {
    fn default() -> CallTotals {
        CallTotals {
            calls: (0..CALL_SLOTS).map(|_| AtomicU64::new(0)).collect(),
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            cycles_sum: AtomicU64::new(0),
            count: AtomicU64::new(0),
            switches: AtomicU8::new(0),
        }
    }
}

impl CallTotals {
    /// The two switches.
    pub fn switches(&self) -> u8 {
        self.switches.load(Ordering::Relaxed)
    }

    pub fn set_switches(&self, switches: u8) {
        self.switches.store(
            switches & (SWITCH_CALLS | SWITCH_LATENCY),
            Ordering::Relaxed,
        );
    }
}

/// A thread's own table, made at its first counted call: 512 saturating counts and 18 latency
/// buckets.
#[derive(Debug)]
pub struct CallMetrics {
    counts: Box<[u32; CALL_SLOTS]>,
    buckets: [u64; BUCKETS],
    cycles_sum: u64,
    count: u64,
}

impl Default for CallMetrics {
    fn default() -> CallMetrics {
        CallMetrics {
            counts: Box::new([0; CALL_SLOTS]),
            buckets: [0; BUCKETS],
            cycles_sum: 0,
            count: 0,
        }
    }
}

impl CallMetrics {
    /// Counts call `nr`.
    pub fn count(&mut self, nr: u64) {
        let c = &mut self.counts[call_slot(nr)];
        *c = c.saturating_add(1);
    }

    /// Times one serve.
    pub fn time(&mut self, cycles: u64) {
        self.buckets[bucket(cycles)] += 1;
        self.cycles_sum = self.cycles_sum.wrapping_add(cycles);
        self.count += 1;
    }

    /// Adds the non-zero entries to the totals and zeroes them.
    pub fn flush(&mut self, totals: &CallTotals) {
        for (i, c) in self.counts.iter_mut().enumerate() {
            if *c != 0 {
                totals.calls[i].fetch_add(u64::from(*c), Ordering::Relaxed);
                *c = 0;
            }
        }
        for (i, b) in self.buckets.iter_mut().enumerate() {
            if *b != 0 {
                totals.buckets[i].fetch_add(*b, Ordering::Relaxed);
                *b = 0;
            }
        }
        if self.count != 0 {
            totals
                .cycles_sum
                .fetch_add(self.cycles_sum, Ordering::Relaxed);
            totals.count.fetch_add(self.count, Ordering::Relaxed);
            self.cycles_sum = 0;
            self.count = 0;
        }
    }

    /// The count of slot `slot`, for a test.
    pub fn slot(&self, slot: usize) -> u32 {
        self.counts[slot]
    }
}

/// A thread's I/O: read and write characters and calls. One writer, relaxed loads and stores.
#[derive(Debug, Default)]
pub struct IoCounters {
    pub rchar: AtomicU64,
    pub wchar: AtomicU64,
    pub syscr: AtomicU64,
    pub syscw: AtomicU64,
    /// The host thread whose page counts the I/O the switcher answers for this thread.
    pub page_owner: std::sync::atomic::AtomicI32,
}

/// Which way a call's I/O counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoKind {
    None,
    Read,
    Write,
    Both,
}

/// The way call `nr` counts.
#[inline]
pub fn io_kind(call: u64) -> IoKind {
    let Ok(call) = u32::try_from(call) else {
        return IoKind::None;
    };
    match call {
        nr::READ | nr::PREAD64 | nr::READV | nr::PREADV | nr::PREADV2 => IoKind::Read,
        nr::WRITE | nr::PWRITE64 | nr::WRITEV | nr::PWRITEV | nr::PWRITEV2 => IoKind::Write,
        nr::SENDFILE | nr::COPY_FILE_RANGE => IoKind::Both,
        _ => IoKind::None,
    }
}

impl IoCounters {
    fn add(counter: &AtomicU64, n: u64) {
        counter.store(
            counter.load(Ordering::Relaxed).wrapping_add(n),
            Ordering::Relaxed,
        );
    }

    /// Accounts call `nr` with `result`: `EBADF` and `EINVAL` count nothing; another error counts
    /// a call of 0 bytes.
    #[inline]
    pub fn account(&self, call: u64, result: &SysResult<u64>) {
        let kind = io_kind(call);
        if kind == IoKind::None {
            return;
        }
        let bytes = match result {
            Ok(n) => *n,
            Err(e) if *e == Errno::EBADF || *e == Errno::EINVAL => return,
            Err(_) => 0,
        };
        if matches!(kind, IoKind::Read | IoKind::Both) {
            Self::add(&self.syscr, 1);
            Self::add(&self.rchar, bytes);
        }
        if matches!(kind, IoKind::Write | IoKind::Both) {
            Self::add(&self.syscw, 1);
            Self::add(&self.wchar, bytes);
        }
    }

    /// Reads, read bytes, writes, write bytes.
    pub fn read(&self) -> [u64; 4] {
        [
            self.syscr.load(Ordering::Relaxed),
            self.rchar.load(Ordering::Relaxed),
            self.syscw.load(Ordering::Relaxed),
            self.wchar.load(Ordering::Relaxed),
        ]
    }

    /// The thread's own counts and those the page of its sentry thread holds of the I/O the
    /// switcher answered for it.
    pub fn total(&self, host: &dyn Host) -> [u64; 4] {
        let mut c = self.read();
        let owner = self.page_owner.load(Ordering::Relaxed);
        if owner > 0 {
            for (a, b) in c.iter_mut().zip(host.answered_io(owner)) {
                *a = a.wrapping_add(b);
            }
        }
        c
    }

    /// The thread's final counts at its end: its total; the page owner becomes 0, so no later
    /// read adds the page again.
    pub fn finish(&self, host: &dyn Host) -> [u64; 4] {
        let c = self.total(host);
        self.page_owner.store(0, Ordering::Relaxed);
        c
    }
}

/// No read gives less user or system time than the read before: a read `(user, system)` of the
/// run time becomes, against the `kept` pair of the last read:
///
/// 1. `run = user + system`; a kept pair whose sum is `run` or more is answered again;
/// 2. `system = max(system, kept system)`, `user = run - system`;
/// 3. a `user` below the kept user becomes the kept user, and `system = run - user`;
/// 4. the pair is kept and answered.
pub fn monotonic_times(kept: &mut (u64, u64), read: (u64, u64)) -> (u64, u64) {
    let run = read.0.saturating_add(read.1);
    if kept.0.saturating_add(kept.1) >= run {
        return *kept;
    }
    let mut system = read.1.max(kept.1);
    let mut user = run - system;
    if user < kept.0 {
        user = kept.0;
        system = run - user;
    }
    *kept = (user, system);
    (user, system)
}

impl Thread {
    /// The thread's user and system time, never less than the read before. A thread with no host
    /// thread (not started, or ended) answers its last read.
    pub fn cpu_times(&self, host: &dyn Host) -> SysResult<(u64, u64)> {
        let tid = self.host_tid();
        if tid <= 0 {
            let kept = self.last_cpu.lock();
            return Ok((kept.user_ns, kept.sys_ns));
        }
        let read = host.thread_cpu(tid)?;
        Ok(self.kept_times(read))
    }

    /// A read `(user, system)` of the thread's time passed through the rule that no read goes
    /// back: answers the adjusted pair and keeps it as the last answer.
    pub fn kept_times(&self, read: (u64, u64)) -> (u64, u64) {
        let mut kept = self.last_cpu.lock();
        let mut pair = (kept.user_ns, kept.sys_ns);
        let answer = monotonic_times(&mut pair, read);
        *kept = CpuKept {
            user_ns: pair.0,
            sys_ns: pair.1,
            run_ns: kept.run_ns.max(pair.0.saturating_add(pair.1)),
        };
        answer
    }

    /// The thread's run time, its scheduling clock: one host read, never less than the read
    /// before nor than its user and system time. A thread with no host thread answers its last.
    pub fn runtime(&self, host: &dyn Host) -> SysResult<u64> {
        let tid = self.host_tid();
        let read = if tid > 0 {
            host.thread_runtime(tid)?
        } else {
            0
        };
        let mut kept = self.last_cpu.lock();
        let run = read
            .max(kept.run_ns)
            .max(kept.user_ns.saturating_add(kept.sys_ns));
        kept.run_ns = run;
        Ok(run)
    }

    /// The run time an ended thread leaves to its process.
    pub fn ended_runtime(&self) -> u64 {
        let kept = self.last_cpu.lock();
        kept.run_ns.max(kept.user_ns.saturating_add(kept.sys_ns))
    }

    /// The thread's last answer, with no read.
    pub fn last_times(&self) -> (u64, u64) {
        let kept = self.last_cpu.lock();
        (kept.user_ns, kept.sys_ns)
    }
}

#[cfg(test)]
#[path = "account.test.rs"]
mod tests;
