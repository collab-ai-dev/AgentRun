//! The judge: from one look to the next, whether to end a process and why.

use std::time::Duration;

use crate::limit::Wall;
use crate::look::MemoryLook;

/// The least time between two ends.
const GAP: Duration = Duration::from_secs(2);
/// The period a churn rate is counted over.
const CHURN_PERIOD: Duration = Duration::from_secs(1);
/// A look further than this from its base says nothing of a rate.
const CHURN_STALE: Duration = Duration::from_secs(3);
/// Churning looks in a row before an end.
const CHURN_LOOKS: u32 = 3;
/// The least refault rate that churns, in pages a second.
const CHURN_FLOOR_PAGES: u64 = 1024;

/// Which limit a judge holds a cgroup to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JudgeLimit {
    /// `memory.high`: the kernel holds an allocator back and reclaims there, so a rise of `high`
    /// counts as at the limit, and a charge that reaches `memory.max` all the same is a wall.
    Soft,
    /// `memory.max`: only `max` and `oom` count as at the limit.
    Hard,
}

/// Why a process is ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Memory reclaim cannot drop reached the limit, less its margin.
    Wall,
    /// File pages faulted back in fast enough for several looks in a row.
    Churn,
}

impl Cause {
    /// The cause as one byte: 0 wall, 1 churn.
    pub fn as_byte(self) -> u8 {
        match self {
            Cause::Wall => 0,
            Cause::Churn => 1,
        }
    }
}

/// The judge's answer to one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing to end.
    Wait,
    /// End a process, for this cause. The answer already counts as an end: the gap starts.
    End(Cause),
}

/// The gap between two ends: 2 s, unless lifted because the memory came back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    last_end: Option<Duration>,
    lifted: bool,
}

impl Gap {
    /// An end happened at `now` (the watch's or the kernel's).
    pub fn start(&mut self, now: Duration) {
        self.last_end = Some(now);
        self.lifted = false;
    }

    /// The memory came back: the next look may end another process at once.
    pub fn lift(&mut self) {
        self.lifted = true;
    }

    /// Whether an end at `now` must wait.
    pub fn holds(&self, now: Duration) -> bool {
        match self.last_end {
            Some(end) if !self.lifted => now.saturating_sub(end) < GAP,
            _ => false,
        }
    }
}

/// The judge's state: the last reading, the churn base and count, and the gap.
#[derive(Clone, Copy, Debug)]
pub struct Judge {
    limit: JudgeLimit,
    last: Option<MemoryLook>,
    churn_base: (u64, Duration),
    churn_count: u32,
    gap: Gap,
}

impl Judge {
    /// A judge that holds a cgroup to `limit`.
    pub fn new(limit: JudgeLimit) -> Judge {
        Judge {
            limit,
            last: None,
            churn_base: (0, Duration::ZERO),
            churn_count: 0,
            gap: Gap::default(),
        }
    }

    /// Churning looks counted in a row.
    pub fn churn_count(&self) -> u32 {
        self.churn_count
    }

    /// The memory came back after an end: lift the gap.
    pub fn lift_gap(&mut self) {
        self.gap.lift();
    }

    /// Judges one reading taken at `now` (a monotonic time from any fixed origin) against
    /// `limit` bytes.
    pub fn look(&mut self, reading: &MemoryLook, now: Duration, limit: u64) -> Verdict {
        let verdict = self.judge(reading, now, limit);
        self.last = Some(*reading);
        verdict
    }

    fn judge(&mut self, reading: &MemoryLook, now: Duration, limit: u64) -> Verdict {
        // 1. The first look only sets where counting starts.
        let Some(last) = self.last else {
            self.reset_churn(reading, now);
            return Verdict::Wait;
        };
        // 2. The kernel ended a process: its kill gets the same gap as the watch's own.
        if reading.oom_kills > last.oom_kills {
            self.gap.start(now);
            self.reset_churn(reading, now);
            return Verdict::Wait;
        }
        // 3. At the limit, or nothing to do.
        let max_rose = reading.max_events > last.max_events;
        let at_limit = max_rose
            || reading.oom_events > last.oom_events
            || (self.limit == JudgeLimit::Soft && reading.high_events > last.high_events);
        if !at_limit {
            self.reset_churn(reading, now);
            return Verdict::Wait;
        }
        // 4. The churn rate, counted over at least a second.
        let (base_refaults, base_time) = self.churn_base;
        let elapsed = now.saturating_sub(base_time);
        if elapsed >= CHURN_PERIOD {
            let elapsed_ms = u64::try_from(elapsed.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            let refaults = reading.file_refaults.saturating_sub(base_refaults);
            let rate = refaults.saturating_mul(1000) / elapsed_ms;
            let floor = CHURN_FLOOR_PAGES.max(reading.file / crate::PAGE_BYTES / 4);
            if elapsed <= CHURN_STALE && rate >= floor {
                self.churn_count += 1;
            } else {
                self.churn_count = 0;
            }
            self.churn_base = (reading.file_refaults, now);
        }
        // 5. The gap.
        if self.gap.holds(now) {
            return Verdict::Wait;
        }
        // 6. The cause.
        let wall = Wall::of(limit).reached_by(reading.held())
            || (self.limit == JudgeLimit::Soft && max_rose);
        let cause = if wall {
            Cause::Wall
        } else if self.churn_count >= CHURN_LOOKS {
            Cause::Churn
        } else {
            return Verdict::Wait;
        };
        // 7. An end.
        self.gap.start(now);
        self.churn_count = 0;
        Verdict::End(cause)
    }

    fn reset_churn(&mut self, reading: &MemoryLook, now: Duration) {
        self.churn_count = 0;
        self.churn_base = (reading.file_refaults, now);
    }
}

#[cfg(test)]
#[path = "judge.test.rs"]
mod tests;
