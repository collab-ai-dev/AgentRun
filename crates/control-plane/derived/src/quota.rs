//! The approximate quota: one counter per tenant (`{prefix}:quota:{tenant}`) that holds `used`,
//! the fence of the reconcile that wrote it, and until when that count is believed.
//!
//! - **Acquire** (API servers): before a create or a fork is sent on, one script takes its charges
//!   while the tenant stays within its limit plus its margin, all or none. O(1), one key. A full
//!   counter whose count nobody corrected in time answers so: it may count sandboxes that ended
//!   long ago, and the caller treats it as no answer.
//! - **Return** (API servers): the end of a sandbox, or a create that left none, gives charges
//!   back. One that fails is left to the next reconcile.
//! - **Reconcile** (the reap tenure holder only): an absolute overwrite of each tenant's count
//!   under the tenure's fence, refused where a newer fence wrote or the tenure is within
//!   [`RECONCILE_MARGIN_MS`] of its end by the store's clock.
//!
//! A counter nobody writes for an hour leaves the store. Every call is bounded by the configured
//! deadline; a call that fails or runs out costs availability by the tenant's degradation rule,
//! never a grant beyond the margin.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::backend::{DerivedBackend, QuotaAnswer, QuotaAsk, QuotaRound};
use crate::config::DerivedConfig;
use crate::error::{Result, TimedOutSnafu};

/// The margin before the tenure's end inside which a reconcile is refused.
pub const RECONCILE_MARGIN_MS: i64 = 5_000;

/// The counters one round trip of a reconcile overwrites.
pub const RECONCILE_BATCH: usize = 256;

/// What an acquire answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquire {
    /// The tenant is charged; it now holds `used`.
    Granted {
        /// The count after the charge.
        used: u64,
    },
    /// The tenant holds its limit plus its margin: `quota_exceeded`.
    Full,
    /// The counter says so, but nobody corrected it in time: it tells nothing.
    Uncounted,
}

/// The approximate quota over one backend.
#[derive(Debug)]
pub struct QuotaCounter<B: DerivedBackend> {
    backend: Arc<B>,
    config: DerivedConfig,
}

impl<B: DerivedBackend> Clone for QuotaCounter<B> {
    fn clone(&self) -> Self {
        QuotaCounter {
            backend: Arc::clone(&self.backend),
            config: self.config.clone(),
        }
    }
}

impl<B: DerivedBackend> QuotaCounter<B> {
    /// The counter over `backend`; the configuration must be valid.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Result<Self> {
        config.validate()?;
        Ok(QuotaCounter { backend, config })
    }

    /// The counter's key of `tenant`.
    pub fn key(&self, tenant: &str) -> String {
        self.config.quota_key(tenant)
    }

    async fn bounded<T>(&self, call: impl Future<Output = Result<T>>) -> Result<T> {
        let deadline = Duration::from_millis(self.config.deadline_ms);
        match tokio::time::timeout(deadline, call).await {
            Ok(answer) => answer,
            Err(_) => TimedOutSnafu {
                deadline_ms: self.config.deadline_ms,
            }
            .fail(),
        }
    }

    /// Takes `charges` of `tenant`, all or none, while it then holds at most `limit` plus `margin`;
    /// `returned` charges the caller still owes the counter are given back first.
    pub async fn acquire(
        &self,
        tenant: &str,
        limit: u64,
        margin: u64,
        charges: u64,
        returned: u64,
    ) -> Result<Acquire> {
        let key = self.key(tenant);
        let ask = QuotaAsk {
            ceiling: limit.saturating_add(margin),
            charges,
            returned,
        };
        let answer = self.bounded(self.backend.quota_acquire(&key, ask)).await?;
        Ok(match answer {
            QuotaAnswer::Charged(used) => Acquire::Granted { used },
            QuotaAnswer::Full => Acquire::Full,
            QuotaAnswer::Uncounted => Acquire::Uncounted,
        })
    }

    /// Gives `charges` of `tenant` back; answers the count after.
    pub async fn give_back(&self, tenant: &str, charges: u64) -> Result<u64> {
        let key = self.key(tenant);
        self.bounded(self.backend.quota_return(&key, charges)).await
    }

    /// Overwrites each tenant's count under `fence`, the tenure's fence that holds until
    /// `lease_until_ms`; the counts are believed for `trusted_ms`. `false` when a write was
    /// refused, and the round stops there (a newer fence holds what it wrote). A batch that fails
    /// is sent once more: an overwrite may be applied twice.
    pub async fn reconcile(
        &self,
        counts: &BTreeMap<String, u64>,
        fence: u64,
        lease_until_ms: i64,
        trusted_ms: i64,
    ) -> Result<bool> {
        let round = QuotaRound {
            fence,
            lease_until_ms,
            margin_ms: RECONCILE_MARGIN_MS,
            trusted_ms,
        };
        let counts: Vec<(String, u64)> = counts
            .iter()
            .map(|(tenant, used)| (self.key(tenant), *used))
            .collect();
        for batch in counts.chunks(RECONCILE_BATCH) {
            let applied = match self
                .bounded(self.backend.quota_overwrite(batch, round))
                .await
            {
                Ok(applied) => applied,
                Err(_) => {
                    self.bounded(self.backend.quota_overwrite(batch, round))
                        .await?
                }
            };
            if !applied {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
