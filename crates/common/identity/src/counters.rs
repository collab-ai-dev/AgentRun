//! Counters that are identities: tenancy, run, execution generation, roster sequence,
//! condemnation.

use std::fmt;

use crate::error::{OverflowSnafu, Refusal, Result, refuse};
use crate::operation::ExecutionId;

/// A sandbox's tenancy: 0 at birth; only the anchor's resume transition raises it, by one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tenancy(pub u64);

impl Tenancy {
    /// The tenancy at birth.
    pub const BIRTH: Tenancy = Tenancy(0);

    /// The next tenancy; an overflow refuses the transition.
    pub fn next(self) -> Result<Tenancy> {
        match self.0.checked_add(1) {
            Some(n) => Ok(Tenancy(n)),
            None => OverflowSnafu { what: "tenancy" }.fail(),
        }
    }
}

impl fmt::Display for Tenancy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A run of a sandbox: the pair (tenancy, execution). Internal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    pub tenancy: Tenancy,
    pub execution: ExecutionId,
}

/// A node-local counter on one sandbox row: 1 when the row is written, one more at each later
/// start and at the end of the run. It never leaves the node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExecutionGeneration(pub u64);

impl ExecutionGeneration {
    /// The generation a newly written row carries.
    pub const FIRST: ExecutionGeneration = ExecutionGeneration(1);

    /// The next generation.
    pub fn next(self) -> Result<ExecutionGeneration> {
        match self.0.checked_add(1) {
            Some(n) => Ok(ExecutionGeneration(n)),
            None => OverflowSnafu {
                what: "execution generation",
            }
            .fail(),
        }
    }

    /// Whether recovery of an interrupted resume or rollback accepts the row's `stored` value
    /// against the value `self` the interrupted start recorded: the value or one more.
    pub fn accepts_recovered(self, stored: ExecutionGeneration) -> bool {
        stored == self || Some(stored.0) == self.0.checked_add(1)
    }
}

/// The Unix time of the roster sequence's epoch, 2026-01-01T00:00:00Z, in milliseconds.
pub const ROSTER_EPOCH_UNIX_MS: u64 = 1_767_225_600_000;

/// The counter bits of a roster sequence.
pub const ROSTER_COUNTER_BITS: u32 = 20;

/// How far ahead of what it hands out a node stores its roster sequence floor.
pub const ROSTER_FLOOR_AHEAD_MS: u64 = 30_000;

/// A roster sequence: `((ms since 2026-01-01T00:00:00Z) << 20) | counter`. It never moves
/// backwards within a node incarnation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RosterSequence(pub u64);

impl RosterSequence {
    /// The sequence of a time and a counter (the counter's low 20 bits).
    pub const fn compose(ms_since_epoch: u64, counter: u32) -> Self {
        RosterSequence(
            (ms_since_epoch << ROSTER_COUNTER_BITS)
                | (counter as u64 & ((1 << ROSTER_COUNTER_BITS) - 1)),
        )
    }

    /// The milliseconds since the epoch.
    pub const fn ms_since_epoch(self) -> u64 {
        self.0 >> ROSTER_COUNTER_BITS
    }

    /// The counter.
    pub const fn counter(self) -> u32 {
        (self.0 & ((1 << ROSTER_COUNTER_BITS) - 1)) as u32
    }
}

/// The issuer of roster sequences on one node incarnation. Pure: the caller passes the clock and
/// stores each new floor durably before it publishes the sequence that asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosterSequencer {
    next_min: u64,
    floor: u64,
}

impl RosterSequencer {
    /// Resumes after a restart at the stored floor: the first sequence is at least the floor,
    /// so nothing handed out before the restart is handed out again.
    pub const fn resume(stored_floor: RosterSequence) -> Self {
        RosterSequencer {
            next_min: stored_floor.0,
            floor: stored_floor.0,
        }
    }

    /// The next sequence at `now_unix_ms`, and the floor to store before publishing it when the
    /// sequence reached the stored floor.
    pub fn next(&mut self, now_unix_ms: u64) -> Result<(RosterSequence, Option<RosterSequence>)> {
        let clock = now_unix_ms.saturating_sub(ROSTER_EPOCH_UNIX_MS) << ROSTER_COUNTER_BITS;
        let value = clock.max(self.next_min);
        let Some(next_min) = value.checked_add(1) else {
            return OverflowSnafu {
                what: "roster sequence",
            }
            .fail();
        };
        self.next_min = next_min;
        let new_floor = if value >= self.floor {
            let ahead = (value >> ROSTER_COUNTER_BITS).saturating_add(ROSTER_FLOOR_AHEAD_MS);
            self.floor = ahead << ROSTER_COUNTER_BITS;
            Some(RosterSequence(self.floor))
        } else {
            None
        };
        Ok((RosterSequence(value), new_floor))
    }
}

/// A condemnation of one origin: one more than the largest of the origin's condemnations,
/// assigned in the transaction that writes it. Always above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Condemnation(u64);

impl Condemnation {
    /// A condemnation number; 0 is refused.
    pub fn new(value: u64) -> Result<Self> {
        if value == 0 {
            return refuse("condemnation", Refusal::OutOfRange);
        }
        Ok(Condemnation(value))
    }

    /// The number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The condemnation after the largest one, `largest`, of the origin.
    pub fn after(largest: Option<Condemnation>) -> Result<Self> {
        match largest.map_or(Some(1), |c| c.0.checked_add(1)) {
            Some(n) => Ok(Condemnation(n)),
            None => OverflowSnafu {
                what: "condemnation",
            }
            .fail(),
        }
    }
}

#[cfg(test)]
#[path = "counters.test.rs"]
mod tests;
