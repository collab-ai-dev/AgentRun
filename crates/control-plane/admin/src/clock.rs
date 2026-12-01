//! The worker's clocks: the wall clock (Unix milliseconds) for what it compares with the store's
//! times and writes, and a monotonic clock for its own lease and backoff arithmetic, so a jump of
//! the wall clock never extends a lease it holds.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The two clocks a worker reads.
pub trait Clock: Send + Sync + 'static {
    /// The wall clock in Unix milliseconds.
    fn now_ms(&self) -> i64;

    /// The monotonic clock: time since an arbitrary start that never moves back.
    fn monotonic(&self) -> Duration;
}

/// The process's clocks.
#[derive(Clone, Copy, Debug)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// Clocks whose monotonic start is now.
    pub fn new() -> Self {
        SystemClock {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        SystemClock::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0)
    }

    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }
}
