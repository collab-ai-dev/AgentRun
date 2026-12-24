//! The approximate quota at the create boundary.
//!
//! A create of a tenant whose policy names an `approx` quota acquires one charge in the derived
//! state before it is queued, while the tenant holds fewer than `quota_limit` plus `quota_margin`;
//! a full counter answers `429 quota_exceeded`. A placed create keeps its charge. Any other gives
//! it back: at once where it left no sandbox for sure, else ([`Charged`]) once what became of
//! every attempt is known, or no node may start one any more. The reap tenure holder's reconcile,
//! which counts what the nodes hold, is what corrects a replica that ended before it could.
//!
//! When the derived state does not answer, the tenant's `redis_degrade` decides: `fail_closed`
//! refuses `503`; `local_rate_limit` admits from a token bucket in this replica
//! (`local_bucket_capacity`, refilled at `local_refill_per_second`), and an empty bucket answers
//! `quota_exceeded`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_cp_derived::{Acquire, QuotaCounter};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{OperationId, TenantId};
use agentrun_internal_api::models::{QuotaMode, RedisDegradeMode, TenantPolicy};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::derived::AnyBackend;
use crate::error::{ApiError, Result};
use crate::metrics::API_METRICS;
use crate::placement::Placer;

const NANOS_PER_SEC: f64 = 1_000_000_000.0;

/// What a create holds of its tenant's quota.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a charge is kept or given back"]
pub enum Charge {
    /// Nothing: the tenant has no approximate quota, or a degraded admit took a local token.
    Nothing,
    /// One charge in the tenant's counter.
    Held(TenantId),
}

/// The charges of ended creates that may wait at once for what became of their attempts. Past
/// it, a charge is left to the reconcile.
const CHARGES_WAITING: usize = 4_096;

/// The charge of a create on its way, given back unless the create is placed: dropped (its caller
/// left, its time ended, or it ended in doubt), it goes back once nothing the create sent can
/// have a sandbox but a stray that is killed.
#[derive(Debug)]
#[must_use = "a charge is kept or given back"]
pub struct Charged {
    gate: Arc<QuotaGate>,
    placer: Arc<dyn Placer>,
    operation: OperationId,
    /// From then on no node may start the create.
    until: tokio::time::Instant,
    charge: Charge,
}

impl Charged {
    /// The charge of the create of `operation`, which no node may start past `until`.
    pub fn new(
        gate: Arc<QuotaGate>,
        placer: Arc<dyn Placer>,
        operation: OperationId,
        until: tokio::time::Instant,
        charge: Charge,
    ) -> Self {
        Charged {
            gate,
            placer,
            operation,
            until,
            charge,
        }
    }

    /// The create is placed: its sandbox holds the charge.
    pub fn keep(mut self) {
        self.charge = Charge::Nothing;
    }

    /// The create left no sandbox for sure, or its sandbox holds a charge of its own. It goes
    /// back though this wait is cut short.
    pub async fn give_back(mut self) {
        let charge = std::mem::replace(&mut self.charge, Charge::Nothing);
        if charge == Charge::Nothing {
            return;
        }
        let gate = Arc::clone(&self.gate);
        let _ = tokio::spawn(async move { gate.release(charge).await }).await;
    }
}

impl Drop for Charged {
    fn drop(&mut self) {
        let charge = std::mem::replace(&mut self.charge, Charge::Nothing);
        if charge == Charge::Nothing {
            return;
        }
        // Past its runtime a replica gives nothing back.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let Some(place) = Waiting::start(&self.gate) else {
            API_METRICS.quota_charges_left_total.inc();
            return;
        };
        let placer = Arc::clone(&self.placer);
        let (operation, until) = (self.operation, self.until);
        runtime.spawn(async move {
            let ended = async {
                // Where nobody will know, the time alone tells.
                if !placer.ended(operation).await {
                    std::future::pending::<()>().await;
                }
            };
            let _ = tokio::time::timeout_at(until, ended).await;
            place.0.release(charge).await;
        });
    }
}

/// A charge that waits for its create's end, counted while it does.
struct Waiting(Arc<QuotaGate>);

impl Waiting {
    fn start(gate: &Arc<QuotaGate>) -> Option<Self> {
        let place = Waiting(Arc::clone(gate));
        (gate.waiting.fetch_add(1, Ordering::Relaxed) < CHARGES_WAITING).then_some(place)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.waiting.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    tokens: f64,
    at_ns: u64,
}

/// The approximate quota of this replica: the shared counters, and the local buckets a tenant
/// degrades to.
#[derive(Debug)]
pub struct QuotaGate {
    counter: QuotaCounter<AnyBackend>,
    buckets: Mutex<AHashMap<TenantId, Bucket>>,
    clock: Arc<dyn Clock>,
    /// The charges of ended creates that wait for what became of their attempts.
    waiting: AtomicUsize,
}

impl QuotaGate {
    /// The gate over the replica's counters, its buckets judged by `clock`.
    pub fn new(counter: QuotaCounter<AnyBackend>, clock: Arc<dyn Clock>) -> Self {
        QuotaGate {
            counter,
            buckets: Mutex::new(AHashMap::new()),
            clock,
            waiting: AtomicUsize::new(0),
        }
    }

    /// Acquires one charge for a create of `tenant` under `policy`, or refuses it.
    pub async fn acquire(&self, tenant: TenantId, policy: &TenantPolicy) -> Result<Charge> {
        if policy.quota_mode != QuotaMode::Approx {
            return Ok(Charge::Nothing);
        }
        let key = tenant.to_string();
        match self
            .counter
            .acquire(&key, policy.quota_limit, policy.quota_margin)
            .await
        {
            Ok(Acquire::Granted { .. }) => Ok(Charge::Held(tenant)),
            Ok(Acquire::Full) => Err(ApiError::refused(
                PublicCode::QuotaExceeded,
                "the tenant holds its quota of sandboxes",
            )),
            Err(error) => {
                tracing::debug!(tenant = %tenant, error = %error, "the quota acquire failed");
                match policy.redis_degrade {
                    RedisDegradeMode::FailClosed => Err(ApiError::refused_when(
                        PublicCode::Internal,
                        Condition::RetryableDependency,
                        "the tenant's quota cannot be read now",
                    )),
                    RedisDegradeMode::LocalRateLimit => {
                        if self.take_local(tenant, policy) {
                            Ok(Charge::Nothing)
                        } else {
                            Err(ApiError::refused(
                                PublicCode::QuotaExceeded,
                                "the tenant's quota cannot be read and its local budget is spent",
                            ))
                        }
                    }
                }
            }
        }
    }

    /// Gives a charge back: its create ended with no sandbox and no unknown attempt. A failure is
    /// logged; the next reconcile corrects the count.
    pub async fn release(&self, charge: Charge) {
        let Charge::Held(tenant) = charge else {
            return;
        };
        if let Err(error) = self.counter.release(&tenant.to_string()).await {
            tracing::debug!(tenant = %tenant, error = %error, "a quota charge was not given back");
        }
    }

    /// Takes one token of `tenant`'s local bucket.
    fn take_local(&self, tenant: TenantId, policy: &TenantPolicy) -> bool {
        let capacity = policy.local_bucket_capacity as f64;
        let now = self.clock.monotonic_ns();
        let mut buckets = self.buckets.lock();
        let bucket = buckets.entry(tenant).or_insert(Bucket {
            tokens: capacity,
            at_ns: now,
        });
        let elapsed = now.saturating_sub(bucket.at_ns) as f64 / NANOS_PER_SEC;
        bucket.tokens = (bucket.tokens + elapsed * policy.local_refill_per_second).min(capacity);
        bucket.at_ns = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
