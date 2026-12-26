//! Where the reconciled approximate quota goes: the derived state's counters
//! ([`QuotaCounter`]), each tenant's an absolute overwrite under the tenure's fence, refused where
//! a newer fence wrote or the tenure is within 5 s of its end. The counters an API server
//! acquires are the ones written here: every deployable uses the one key prefix.

use std::collections::BTreeMap;
use std::future::Future;

use agentrun_cp_derived::{DerivedBackend, QuotaCounter};

/// The sink of reconciled quota.
pub trait QuotaSink: Send + Sync + 'static {
    /// Overwrites each tenant's count under `fence`, to be believed for `trusted_ms`; `false` when
    /// a write was refused.
    fn reconcile(
        &self,
        counts: &BTreeMap<String, u64>,
        fence: u64,
        lease_until_ms: i64,
        trusted_ms: i64,
    ) -> impl Future<Output = agentrun_cp_derived::Result<bool>> + Send;
}

impl<B: DerivedBackend> QuotaSink for QuotaCounter<B> {
    fn reconcile(
        &self,
        counts: &BTreeMap<String, u64>,
        fence: u64,
        lease_until_ms: i64,
        trusted_ms: i64,
    ) -> impl Future<Output = agentrun_cp_derived::Result<bool>> + Send {
        QuotaCounter::reconcile(self, counts, fence, lease_until_ms, trusted_ms)
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
