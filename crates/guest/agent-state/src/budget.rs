//! One byte budget shared by many holders, with no lock.

use std::sync::atomic::{AtomicU64, Ordering};

/// A budget of bytes that holders take from and give back to. It never lends past its limit.
#[derive(Debug)]
pub struct ByteBudget {
    limit: u64,
    used: AtomicU64,
}

impl ByteBudget {
    /// A budget of `limit` bytes, all free.
    pub const fn new(limit: u64) -> ByteBudget {
        ByteBudget {
            limit,
            used: AtomicU64::new(0),
        }
    }

    /// The limit.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Bytes taken.
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Acquire)
    }

    /// Bytes free.
    pub fn available(&self) -> u64 {
        self.limit.saturating_sub(self.used())
    }

    /// Takes `bytes` whole, or nothing.
    pub fn try_take(&self, bytes: u64) -> bool {
        self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes).filter(|total| *total <= self.limit)
            })
            .is_ok()
    }

    /// Takes as much of `bytes` as is free; answers what it took.
    pub fn take_up_to(&self, bytes: u64) -> u64 {
        let mut taken = 0;
        // The closure only computes; it always answers `Some`, so the update cannot fail.
        let _ = self
            .used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                taken = bytes.min(self.limit.saturating_sub(used));
                Some(used + taken)
            });
        taken
    }

    /// Gives `bytes` back. Giving back more than was taken leaves the budget empty, never below.
    pub fn give(&self, bytes: u64) {
        let _ = self
            .used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                Some(used.saturating_sub(bytes))
            });
    }
}

#[cfg(test)]
#[path = "budget.test.rs"]
mod tests;
