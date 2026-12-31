//! The descriptors a VMM is given, and its descriptor limit.
//!
//! What a child is given waits in a spawn block: low descriptor numbers the control process
//! reserves once at its start, each close-on-exec and none empty.
//!
//! | Numbers | Hold |
//! |---|---|
//! | 3 to 34 | `/dev/null`: the numbers a child is given descriptors at |
//! | 35 | The shared `/dev/null`, the source of every standard descriptor |
//! | 36 on | Slots: a spawn leases one per descriptor it gives, copies the descriptor in, and puts `/dev/null` back when the clone returns; a spawn that finds too few idle slots waits for one |
//!
//! The child takes a table of its own with `close_range(bound, ~0, CLOSE_RANGE_UNSHARE)`, which
//! copies only the numbers below the bound (its highest slot and below), so every child makes a
//! small table whatever the control process holds.

use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

use crate::error::{DriverError, Result};

/// The first number a child is given a descriptor at.
pub const CHILD_FIRST_FD: i32 = 3;
/// The last number a child is given a descriptor at.
pub const CHILD_LAST_FD: i32 = 34;
/// The most descriptors one spawn gives.
pub const MAX_GIVEN: usize = (CHILD_LAST_FD - CHILD_FIRST_FD + 1) as usize;
/// The shared `/dev/null`.
pub const SHARED_DEVNULL_FD: i32 = 35;
/// The first slot.
pub const FIRST_SLOT_FD: i32 = 36;
/// The slots reserved for each thread that can spawn at once.
pub const SLOTS_PER_SPAWNING_THREAD: usize = 2;
/// What a VMM's descriptor limit adds to `network.ingress.max_sandbox_connections`: devices,
/// listeners, the node's own agent connections and the streams that have named no port yet.
pub const NOFILE_EXTRA: u64 = 1024;

/// A VMM's `RLIMIT_NOFILE`, soft and hard: every owner-ingress session is one connection to the
/// VMM's vsock socket, and one descriptor of the VMM. The limit is never inherited from the control process, whose limit would
/// give every VMM a table of megabytes.
pub fn nofile_limit(max_sandbox_connections: u64) -> u64 {
    max_sandbox_connections.saturating_add(NOFILE_EXTRA)
}

/// What one spawn's descriptors are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptorPlan {
    /// Each leased slot and the number the child gives it, in order: the jail's TAP queues from
    /// 3, then the vCPU cgroup descriptor of a resizable VM.
    pub moves: Vec<(i32, i32)>,
    /// The `close_range` bound: the numbers below it are copied into the child's table.
    pub bound: i32,
    /// The child's `RLIMIT_NOFILE`.
    pub nofile: u64,
}

impl DescriptorPlan {
    /// Plans a spawn that gives one descriptor per leased slot, in order. More than 32 are
    /// refused before any process exists, and so is a limit that would not cover one.
    pub fn new(slots: &[i32], max_sandbox_connections: u64) -> Result<Self> {
        DescriptorPlan::with_nofile(slots, nofile_limit(max_sandbox_connections))
    }

    /// Plans a spawn that gives one descriptor per leased slot under the limit `nofile`. A spawn
    /// that gives none keeps only the block, to the shared `/dev/null`.
    pub fn with_nofile(slots: &[i32], nofile: u64) -> Result<Self> {
        if slots.len() > MAX_GIVEN {
            return Err(DriverError::unsupported(
                "the VMM's spawn",
                format!("{} descriptors given, above {MAX_GIVEN}", slots.len()),
            ));
        }
        if slots.iter().any(|slot| *slot < FIRST_SLOT_FD) {
            return Err(DriverError::unsupported(
                "the VMM's spawn",
                "a descriptor is not in a slot of the spawn block",
            ));
        }
        let moves: Vec<(i32, i32)> = slots
            .iter()
            .zip(CHILD_FIRST_FD..)
            .map(|(slot, number)| (*slot, number))
            .collect();
        let highest = slots.iter().copied().max().unwrap_or(SHARED_DEVNULL_FD);
        let bound = highest + 1;
        if u64::try_from(bound).map_or(true, |bound| bound > nofile) {
            return Err(DriverError::unsupported(
                "the VMM's spawn",
                format!("the descriptor limit {nofile} does not cover the spawn's descriptors"),
            ));
        }
        Ok(DescriptorPlan {
            moves,
            bound,
            nofile,
        })
    }
}

/// The spawn block's slots, leased to spawns.
#[derive(Debug)]
pub struct SpawnSlots {
    idle: Mutex<Vec<i32>>,
    freed: Condvar,
    total: usize,
}

impl SpawnSlots {
    /// The slots of a control process whose `threads` can spawn at once: two each, from 36.
    pub fn new(threads: usize) -> Self {
        let total = threads.max(1) * SLOTS_PER_SPAWNING_THREAD;
        let idle = (0..total)
            .rev()
            .map(|i| FIRST_SLOT_FD + i32::try_from(i).unwrap_or(i32::MAX - FIRST_SLOT_FD))
            .collect();
        SpawnSlots {
            idle: Mutex::new(idle),
            freed: Condvar::new(),
            total,
        }
    }

    /// The number of slots.
    pub fn total(&self) -> usize {
        self.total
    }

    /// Leases `count` slots, waiting until `deadline` for enough to be idle.
    pub fn lease(&self, count: usize, deadline: Instant) -> Result<SlotLease<'_>> {
        if count > self.total || count > MAX_GIVEN {
            return Err(DriverError::unsupported(
                "the VMM's spawn",
                format!("{count} slots asked of a block of {}", self.total),
            ));
        }
        let mut idle = self.idle.lock();
        while idle.len() < count {
            if self.freed.wait_until(&mut idle, deadline).timed_out() && idle.len() < count {
                return Err(DriverError::retry_after(
                    "the VMM's spawn",
                    Duration::from_millis(1),
                    "no idle slot of the spawn block",
                ));
            }
        }
        let at = idle.len() - count;
        let mut slots = idle.split_off(at);
        slots.sort_unstable();
        Ok(SlotLease { block: self, slots })
    }

    fn give_back(&self, slots: &[i32]) {
        self.idle.lock().extend_from_slice(slots);
        self.freed.notify_all();
    }
}

/// Leased slots, given back when dropped (once the clone returned and `/dev/null` is back in
/// each).
#[derive(Debug)]
pub struct SlotLease<'a> {
    block: &'a SpawnSlots,
    slots: Vec<i32>,
}

impl SlotLease<'_> {
    /// The leased slot numbers, ascending.
    pub fn slots(&self) -> &[i32] {
        &self.slots
    }
}

impl Drop for SlotLease<'_> {
    fn drop(&mut self) {
        self.block.give_back(&self.slots);
    }
}

#[cfg(test)]
#[path = "descriptors.test.rs"]
mod tests;
