//! The shard a thread updates in a sharded family.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The next thread's slot: threads take slots in the order they first update a sharded family.
static NEXT_SLOT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static SLOT: usize = NEXT_SLOT.fetch_add(1, Ordering::Relaxed);
}

/// This thread's slot. Consecutive threads take consecutive slots, so up to `S` threads update
/// `S` distinct shards. A thread whose locals are already destroyed uses slot 0.
#[inline]
pub(crate) fn thread_slot() -> usize {
    SLOT.try_with(|slot| *slot).unwrap_or(0)
}

/// Fails (at compile time, in a constant context) unless `shards` is a power of two from 1 to 64.
pub(crate) const fn check_shards(shards: usize) {
    assert!(
        shards >= 1 && shards <= 64 && shards.is_power_of_two(),
        "a sharded family has a power of two of shards, 1 to 64"
    );
}

#[cfg(test)]
#[path = "shard.test.rs"]
mod tests;
