//! When a failed publication step is tried again.
//!
//! A retryable failure waits `publication.retry_after_secs` (15 s), jittered so the nodes of a
//! cell that lost one origin do not come back to it at once; a blocked failure asks an operator
//! again every `publication.reprobe_after_secs` (300 s), and at once on a daemon restart; a
//! terminal failure is never tried again.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use crate::error::FailureClass;

/// The default wait of a retryable failure.
pub const RETRY_AFTER: Duration = Duration::from_secs(15);
/// The default wait before an operator is asked again about a blocked job.
pub const REPROBE_AFTER: Duration = Duration::from_secs(300);

/// When a failed step is tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// The wait of a retryable failure, before jitter.
    pub retry_after: Duration,
    /// The wait before a blocked job is asked about again.
    pub reprobe_after: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            retry_after: RETRY_AFTER,
            reprobe_after: REPROBE_AFTER,
        }
    }
}

impl RetryPolicy {
    /// A policy of `retry_after` and `reprobe_after`, at least a second each.
    pub fn new(retry_after: Duration, reprobe_after: Duration) -> Self {
        RetryPolicy {
            retry_after: retry_after.max(Duration::from_secs(1)),
            reprobe_after: reprobe_after.max(Duration::from_secs(1)),
        }
    }

    /// The wait before a job that failed as `class` is tried again, `jitter` drawn from
    /// `[0, 1)`: a retryable wait spreads over half to one and a half of `retry_after`; a
    /// blocked job waits `reprobe_after`; a terminal one never comes back.
    pub fn after(&self, class: FailureClass, jitter: f64) -> Option<Duration> {
        match class {
            FailureClass::Retryable => {
                let spread = 0.5 + jitter.clamp(0.0, 1.0);
                Some(self.retry_after.mul_f64(spread))
            }
            FailureClass::Blocked => Some(self.reprobe_after),
            FailureClass::Terminal => None,
        }
    }
}

/// A source of jitter: a fresh draw from `[0, 1)` for each wait.
#[derive(Debug)]
pub struct Jitter {
    state: RandomState,
    draws: u64,
}

impl Default for Jitter {
    fn default() -> Self {
        Jitter::new()
    }
}

impl Jitter {
    /// A source keyed at random for this process.
    pub fn new() -> Self {
        Jitter {
            state: RandomState::new(),
            draws: 0,
        }
    }

    /// The next draw from `[0, 1)`.
    pub fn draw(&mut self) -> f64 {
        self.draws = self.draws.wrapping_add(1);
        let mut hasher = self.state.build_hasher();
        hasher.write_u64(self.draws);
        // The top 53 bits make a uniform double in [0, 1).
        (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
#[path = "retry.test.rs"]
mod tests;
