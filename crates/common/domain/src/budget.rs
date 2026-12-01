//! A create's budget and its lateness bound. Time is always a parameter: nothing here reads a
//! clock.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{BudgetExhaustedSnafu, LateSnafu, Result, invalid};

/// The time a node may spend on one attempt of a create, at least 1 ms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Budget(u64);

impl Budget {
    /// A budget of `ms` milliseconds; 0 is refused.
    pub fn from_ms(ms: u64) -> Result<Self> {
        if ms == 0 {
            return invalid("budget_ms", "at least 1");
        }
        Ok(Budget(ms))
    }

    /// The node budget of a create: its `timeout` less the time already spent less the return
    /// margin. No time left is `budget_exhausted` (a create answers `capacity_unavailable`).
    pub fn for_create(timeout_ms: u64, spent_ms: u64, margin: ReturnMargin) -> Result<Self> {
        let left = timeout_ms
            .saturating_sub(spent_ms)
            .saturating_sub(margin.for_timeout(timeout_ms));
        if left == 0 {
            return BudgetExhaustedSnafu {
                timeout_ms,
                spent_ms,
            }
            .fail();
        }
        Ok(Budget(left))
    }

    /// The budget in milliseconds.
    pub const fn as_ms(self) -> u64 {
        self.0
    }

    /// The budget as a duration.
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.0)
    }

    /// The lateness bound of an attempt sent at `now_unix_ms` with this budget.
    pub const fn not_after(self, now_unix_ms: u64) -> NotAfter {
        NotAfter(now_unix_ms.saturating_add(self.0))
    }
}

impl fmt::Display for Budget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ms", self.0)
    }
}

impl TryFrom<u64> for Budget {
    type Error = crate::error::DomainError;

    fn try_from(ms: u64) -> Result<Self> {
        Budget::from_ms(ms)
    }
}

impl From<Budget> for u64 {
    fn from(budget: Budget) -> Self {
        budget.0
    }
}

/// The time a create keeps back to carry its answer home: `margin_ms` where the timeout is at
/// least `from_ms`, none below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReturnMargin {
    margin_ms: u64,
    from_ms: u64,
}

impl ReturnMargin {
    /// The margin by default: 1,000 ms from a timeout of 3,000 ms.
    pub const DEFAULT: ReturnMargin = ReturnMargin {
        margin_ms: 1_000,
        from_ms: 3_000,
    };

    /// A margin of `margin_ms`, kept from a timeout of `from_ms`; the margin is below `from_ms`.
    pub fn new(margin_ms: u64, from_ms: u64) -> Result<Self> {
        if margin_ms >= from_ms {
            return invalid(
                "create_return_margin_ms",
                "below create_return_margin_from_ms",
            );
        }
        Ok(ReturnMargin { margin_ms, from_ms })
    }

    /// The margin a create of `timeout_ms` keeps back.
    pub const fn for_timeout(self, timeout_ms: u64) -> u64 {
        if timeout_ms >= self.from_ms {
            self.margin_ms
        } else {
            0
        }
    }

    /// The margin.
    pub const fn margin_ms(self) -> u64 {
        self.margin_ms
    }

    /// The smallest timeout that keeps the margin.
    pub const fn from_ms(self) -> u64 {
        self.from_ms
    }
}

impl Default for ReturnMargin {
    fn default() -> Self {
        ReturnMargin::DEFAULT
    }
}

/// The last instant, in Unix milliseconds on the node's clock, at which a node may admit a
/// create. A create is late only by this bound, checked at receipt and again in the admitting
/// transaction; no decision reads the time hint of an identity. It never moves across retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NotAfter(u64);

impl NotAfter {
    /// The bound at `unix_ms`.
    pub const fn from_unix_ms(unix_ms: u64) -> Self {
        NotAfter(unix_ms)
    }

    /// The bound as Unix milliseconds.
    pub const fn unix_ms(self) -> u64 {
        self.0
    }

    /// Whether a create is late at `now_unix_ms`: admission at the bound itself is in time.
    pub const fn is_late(self, now_unix_ms: u64) -> bool {
        now_unix_ms > self.0
    }

    /// Refuses admission at `now_unix_ms` past the bound (`request_deadline_exceeded`).
    pub fn check(self, now_unix_ms: u64) -> Result<()> {
        if self.is_late(now_unix_ms) {
            return LateSnafu {
                not_after_unix_ms: self.0,
                now_unix_ms,
            }
            .fail();
        }
        Ok(())
    }

    /// The time left at `now_unix_ms` as a budget, or `None` when none is left.
    pub fn remaining(self, now_unix_ms: u64) -> Option<Budget> {
        let left = self.0.saturating_sub(now_unix_ms);
        (left > 0).then_some(Budget(left))
    }

    /// The bound moved later by `allowance_ms`, as an unknown attempt is passed over only after
    /// its bound plus the clock skew allowance.
    pub const fn with_allowance(self, allowance_ms: u64) -> Self {
        NotAfter(self.0.saturating_add(allowance_ms))
    }
}

impl fmt::Display for NotAfter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<i64> for NotAfter {
    type Error = crate::error::DomainError;

    fn try_from(unix_ms: i64) -> Result<Self> {
        match u64::try_from(unix_ms) {
            Ok(unix_ms) => Ok(NotAfter(unix_ms)),
            Err(_) => invalid("not_after", "at least 0"),
        }
    }
}

#[cfg(test)]
#[path = "budget.test.rs"]
mod tests;
