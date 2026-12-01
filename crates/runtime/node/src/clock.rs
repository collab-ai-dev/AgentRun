//! The wall clock the engine reads for deadlines, retention and the times it records.
//!
//! Every running deadline, idle time and retention is a wall clock instant in Unix milliseconds,
//! because it is stored and outlives the process. Waits inside one call (an attempt's budget, a
//! bound on a guest's answer) use the monotonic clock, so a jump of the wall clock moves no lease
//! and no wait.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The wall clock, in Unix milliseconds.
pub trait Clock: Send + Sync + std::fmt::Debug {
    /// Now, in Unix milliseconds.
    fn now_ms(&self) -> i64;
}

/// The host's wall clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
            })
    }
}

/// A wall clock a test or a drill sets and moves, to drive expiry, idleness and retention, and
/// to jump the clock under a running node.
#[derive(Clone, Debug)]
pub struct ManualClock {
    now: Arc<AtomicI64>,
}

impl ManualClock {
    /// A clock at `now_ms`.
    pub fn new(now_ms: i64) -> Self {
        ManualClock {
            now: Arc::new(AtomicI64::new(now_ms)),
        }
    }

    /// Moves the clock by `delta_ms`, which may be negative.
    pub fn advance(&self, delta_ms: i64) {
        self.now.fetch_add(delta_ms, Ordering::SeqCst);
    }

    /// Sets the clock.
    pub fn set(&self, now_ms: i64) {
        self.now.store(now_ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// `now_ms` plus `secs` seconds, saturating.
pub(crate) fn after_secs(now_ms: i64, secs: u64) -> i64 {
    let millis = i64::try_from(secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
    now_ms.saturating_add(millis)
}
