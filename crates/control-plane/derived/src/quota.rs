//! The approximate quota: one counter per tenant (`{prefix}:quota:{tenant}`) that holds `used` and
//! the fence of the reconcile that wrote it.
//!
//! - **Acquire** (API servers): before a create is queued, one script charges the tenant while it
//!   holds fewer than its limit plus its margin; a full counter refuses. O(1), one key.
//! - **Adjust** (API servers): a create that ends with no sandbox and no unknown attempt gives its
//!   charge back. A failed adjust is logged; the next reconcile corrects it.
//! - **Reconcile** (the reap tenure holder only): an absolute overwrite of each tenant's count
//!   under the tenure's fence, refused where a newer fence wrote or the tenure is within
//!   [`RECONCILE_MARGIN_MS`] of its end by the store's clock.
//!
//! Every call is bounded by the configured deadline; a call that fails or runs out costs
//! availability by the tenant's degradation rule, never a grant beyond the margin.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::backend::DerivedBackend;
use crate::config::DerivedConfig;
use crate::error::{Result, TimedOutSnafu};

/// The margin before the tenure's end inside which a reconcile is refused.
pub const RECONCILE_MARGIN_MS: i64 = 5_000;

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

    /// Charges one sandbox to `tenant` while it holds fewer than `limit` plus `margin`.
    pub async fn acquire(&self, tenant: &str, limit: u64, margin: u64) -> Result<Acquire> {
        let key = self.key(tenant);
        let ceiling = limit.saturating_add(margin);
        let answer = self
            .bounded(self.backend.quota_acquire(&key, ceiling))
            .await?;
        Ok(match answer {
            Some(used) => Acquire::Granted { used },
            None => Acquire::Full,
        })
    }

    /// Gives one charge of `tenant` back; answers the count after.
    pub async fn release(&self, tenant: &str) -> Result<u64> {
        let key = self.key(tenant);
        self.bounded(self.backend.quota_adjust(&key, -1)).await
    }

    /// Overwrites each tenant's count under `fence`, the tenure's fence that holds until
    /// `lease_until_ms`; `false` when a write was refused, and the round stops there (a newer
    /// fence holds every key it wrote).
    pub async fn reconcile(
        &self,
        counts: &BTreeMap<String, u64>,
        fence: u64,
        lease_until_ms: i64,
    ) -> Result<bool> {
        for (tenant, used) in counts {
            let key = self.key(tenant);
            let applied = self
                .bounded(self.backend.quota_reconcile(
                    &key,
                    *used,
                    fence,
                    lease_until_ms,
                    RECONCILE_MARGIN_MS,
                ))
                .await?;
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
