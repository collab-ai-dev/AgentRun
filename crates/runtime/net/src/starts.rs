//! The starts of VMs that run on the node: what every pool makes way for whose work takes the
//! kernel locks a start waits for.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How long the node counts as busy with starts after the last one ended.
pub const START_QUIET: Duration = Duration::from_millis(100);

/// The starts that run now, each from its begin to its end. Counted beside every pool, so a start
/// takes no lock of one.
#[derive(Debug)]
pub struct RunningStarts {
    /// What `last_end` counts from.
    origin: Instant,
    running: AtomicUsize,
    /// When the last start ended, in nanoseconds after `origin` plus one; 0 where none did.
    last_end: AtomicU64,
}

impl Default for RunningStarts {
    fn default() -> Self {
        RunningStarts {
            origin: Instant::now(),
            running: AtomicUsize::new(0),
            last_end: AtomicU64::new(0),
        }
    }
}

impl RunningStarts {
    /// A start began.
    pub fn began(&self) {
        self.running.fetch_add(1, Ordering::Relaxed);
    }

    /// A start ended, however it did. Answers whether none runs any more: who paces its work by
    /// the starts looks again then.
    pub fn ended(&self) -> bool {
        // Before the count falls, so no look finds the node quiet in between. The later of two
        // ends that cross stands.
        self.last_end
            .fetch_max(self.nanoseconds(Instant::now()) + 1, Ordering::Relaxed);
        let less = |running: usize| running.checked_sub(1);
        // The release pairs with the acquire of `busy`: who sees the count at 0 sees the end.
        self.running
            .fetch_update(Ordering::Release, Ordering::Relaxed, less)
            .is_ok_and(|before| before == 1)
    }

    /// Starts that run now.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::Relaxed)
    }

    /// Whether the node is busy with starts at `now`: one runs, or the last ended less than
    /// [`START_QUIET`] ago.
    pub fn busy(&self, now: Instant) -> bool {
        if self.running.load(Ordering::Acquire) > 0 {
            return true;
        }
        let ended = match self.last_end.load(Ordering::Relaxed) {
            0 => return false,
            at => Duration::from_nanos(at - 1),
        };
        Duration::from_nanos(self.nanoseconds(now)) < ended + START_QUIET
    }

    fn nanoseconds(&self, now: Instant) -> u64 {
        let since = now.saturating_duration_since(self.origin).as_nanos();
        // 584 years fit.
        u64::try_from(since).unwrap_or(u64::MAX - 1)
    }
}

#[cfg(test)]
#[path = "starts.test.rs"]
mod tests;
