//! The reap master's quota sink in a run: the derived state's counters, written as production
//! writes them, with each reconcile recorded so the quota invariant knows what the counter was
//! last told and when.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_admin::quota::QuotaSink;
use agentrun_cp_derived::{MemoryBackend, QuotaCounter};
use parking_lot::Mutex;

use crate::time::SimClock;

/// One reconcile the reap master sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconcile {
    /// When it was sent.
    pub at_ms: i64,
    /// The tenure's fence it carried.
    pub fence: u64,
    /// Each tenant's count.
    pub counts: BTreeMap<String, u64>,
    /// Whether every write applied.
    pub applied: bool,
}

/// The reconciles of a run. Cloning shares it.
#[derive(Clone, Debug, Default)]
pub struct QuotaLog {
    entries: Arc<Mutex<Vec<Reconcile>>>,
}

impl QuotaLog {
    /// Every reconcile, oldest first.
    pub fn entries(&self) -> Vec<Reconcile> {
        self.entries.lock().clone()
    }

    /// The reconciles after the first `known`.
    pub fn since(&self, known: usize) -> Vec<Reconcile> {
        let entries = self.entries.lock();
        entries.get(known..).unwrap_or_default().to_vec()
    }

    /// The last reconcile that applied.
    pub fn last_applied(&self) -> Option<Reconcile> {
        self.entries
            .lock()
            .iter()
            .rev()
            .find(|r| r.applied)
            .cloned()
    }

    pub(crate) fn record(&self, reconcile: Reconcile) {
        self.entries.lock().push(reconcile);
    }
}

/// The quota sink of an admin process in a run.
#[derive(Debug)]
pub struct SimQuotaSink {
    counter: QuotaCounter<MemoryBackend>,
    log: QuotaLog,
    clock: SimClock,
}

impl SimQuotaSink {
    /// The sink over `counter`, recording into `log`.
    pub fn new(counter: QuotaCounter<MemoryBackend>, log: QuotaLog, clock: SimClock) -> Self {
        SimQuotaSink {
            counter,
            log,
            clock,
        }
    }
}

impl QuotaSink for SimQuotaSink {
    async fn reconcile(
        &self,
        counts: &BTreeMap<String, u64>,
        fence: u64,
        lease_until_ms: i64,
        trusted_ms: i64,
    ) -> agentrun_cp_derived::Result<bool> {
        let answer = self
            .counter
            .reconcile(counts, fence, lease_until_ms, trusted_ms)
            .await;
        self.log.record(Reconcile {
            at_ms: self.clock.now_i64(),
            fence,
            counts: counts.clone(),
            applied: matches!(answer, Ok(true)),
        });
        answer
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
