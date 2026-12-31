//! A count of what the agent turned away, for a log that a flood must not fill.

use std::sync::atomic::{AtomicU64, Ordering};

/// How often something happened.
#[derive(Debug, Default)]
pub struct Tally(AtomicU64);

impl Tally {
    /// Counts one more, and answers the count where it is worth a line: at 1, 2, 4, 8 and so on.
    pub fn count(&self) -> Option<u64> {
        let count = self.0.fetch_add(1, Ordering::Relaxed) + 1;
        count.is_power_of_two().then_some(count)
    }
}

#[cfg(test)]
#[path = "tally.test.rs"]
mod tests;
