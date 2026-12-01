//! Simulated time: one clock every component of a run reads, moved only by the interleaving as
//! it takes its next event. No component reads the wall clock and nothing sleeps.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_scheduling::UnixMs;

/// The Unix time, in milliseconds, at which every run starts: a fixed instant, so one seed
/// replays to the same instants.
pub const EPOCH_MS: u64 = 1_767_225_600_000;

/// The run's clock. Cloning shares it.
#[derive(Clone, Debug)]
pub struct SimClock {
    now_ms: Arc<AtomicU64>,
}

impl Default for SimClock {
    fn default() -> Self {
        SimClock::new()
    }
}

impl SimClock {
    /// A clock at [`EPOCH_MS`].
    pub fn new() -> Self {
        SimClock {
            now_ms: Arc::new(AtomicU64::new(EPOCH_MS)),
        }
    }

    /// The instant now.
    pub fn now(&self) -> UnixMs {
        UnixMs(self.now_ms.load(Ordering::SeqCst))
    }

    /// The instant now in Unix milliseconds, as the store and the admin worker spell it.
    pub fn now_i64(&self) -> i64 {
        i64::try_from(self.now().0).unwrap_or(i64::MAX)
    }

    /// The time since the run started.
    pub fn elapsed(&self) -> Duration {
        Duration::from_millis(self.now().0.saturating_sub(EPOCH_MS))
    }

    /// Moves the clock to `at`; a clock never moves back.
    pub fn advance_to(&self, at: UnixMs) -> u64 {
        let before = self.now_ms.fetch_max(at.0, Ordering::SeqCst);
        at.0.saturating_sub(before)
    }
}

impl agentrun_cp_admin::clock::Clock for SimClock {
    fn now_ms(&self) -> i64 {
        self.now_i64()
    }

    fn monotonic(&self) -> Duration {
        self.elapsed()
    }
}

impl agentrun_cp_store::backend::Clock for SimClock {
    fn now_ms(&self) -> i64 {
        self.now_i64()
    }
}

#[cfg(test)]
#[path = "time.test.rs"]
mod tests;
