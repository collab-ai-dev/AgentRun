//! Approximate quota: an O(1) acquire of a tenant's charge in the derived state before a create
//! is queued.

use serde::{Deserialize, Serialize};

use crate::value::UnixMs;

/// Whether a tenant's quota is enforced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaMode {
    /// No quota.
    #[default]
    Off,
    /// The approximate quota over live nodes.
    Approx,
}

/// What a tenant's create does when the derived state cannot answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedisDegrade {
    /// Admit from a token bucket in the replica.
    #[default]
    LocalRateLimit,
    /// Refuse `503`.
    FailClosed,
}

/// The answer of a quota acquire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuotaDecision {
    /// The charge is taken: queue the create.
    Admit,
    /// The quota is full: `429 quota_exceeded`.
    Exceeded,
    /// The derived state is unavailable and the tenant fails closed: `503`.
    Unavailable,
    /// The derived state is unavailable: admit from the replica's local token bucket.
    LocalRateLimit,
}

/// A tenant's approximate quota: a counter bounded by `limit + margin`. Only the reap tenure
/// holder reconciles the counter with the live rosters; an unknown create attempt keeps its
/// charge until it ends at its node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ApproximateQuota {
    /// Whether the quota is enforced.
    pub mode: QuotaMode,
    /// The sandboxes the tenant may hold.
    pub limit: u64,
    /// How far past the limit an acquire may go, for the counter's lag.
    pub margin: u64,
    /// What a create does when the derived state cannot answer.
    pub degrade: RedisDegrade,
}

impl ApproximateQuota {
    /// The most charges the counter may hold.
    pub const fn bound(&self) -> u64 {
        self.limit.saturating_add(self.margin)
    }

    /// The answer to an acquire that found `charged` charges before its own.
    pub const fn acquire(&self, charged: u64) -> QuotaDecision {
        match self.mode {
            QuotaMode::Off => QuotaDecision::Admit,
            QuotaMode::Approx if charged < self.bound() => QuotaDecision::Admit,
            QuotaMode::Approx => QuotaDecision::Exceeded,
        }
    }

    /// The answer to an acquire the derived state could not take.
    pub const fn unavailable(&self) -> QuotaDecision {
        match (self.mode, self.degrade) {
            (QuotaMode::Off, _) => QuotaDecision::Admit,
            (QuotaMode::Approx, RedisDegrade::FailClosed) => QuotaDecision::Unavailable,
            (QuotaMode::Approx, RedisDegrade::LocalRateLimit) => QuotaDecision::LocalRateLimit,
        }
    }
}

/// The token bucket a replica admits creates from while the derived state cannot answer and the
/// tenant degrades to `local_rate_limit`: `rate_per_sec` tokens a second, at most `burst` held.
/// Tokens are kept in thousandths, so a slow rate still refills between calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TokenBucket {
    rate_per_sec: u64,
    burst: u64,
    milli_tokens: u64,
    last: UnixMs,
}

impl TokenBucket {
    /// A full bucket at `now`.
    pub const fn new(rate_per_sec: u64, burst: u64, now: UnixMs) -> Self {
        TokenBucket {
            rate_per_sec,
            burst,
            milli_tokens: burst.saturating_mul(1_000),
            last: now,
        }
    }

    fn refill(&mut self, now: UnixMs) {
        let elapsed = now.since(self.last);
        if elapsed == 0 {
            return;
        }
        // Thousandths of a token per millisecond is the rate per second.
        let added = elapsed.saturating_mul(self.rate_per_sec);
        self.milli_tokens = self
            .milli_tokens
            .saturating_add(added)
            .min(self.burst.saturating_mul(1_000));
        self.last = now;
    }

    /// Takes one token at `now`; answers whether one was there.
    pub fn try_take(&mut self, now: UnixMs) -> bool {
        self.refill(now);
        if self.milli_tokens >= 1_000 {
            self.milli_tokens -= 1_000;
            true
        } else {
            false
        }
    }

    /// Whole tokens held at `now`.
    pub fn available(&mut self, now: UnixMs) -> u64 {
        self.refill(now);
        self.milli_tokens / 1_000
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
