//! The approximate quota where sandboxes start and end.
//!
//! A create of a tenant whose policy names an `approx` quota takes one charge in the derived state
//! before it is queued, and a fork one for each child it will start, all or none, while the tenant
//! stays within `quota_limit` plus `quota_margin`; a full counter answers `429 quota_exceeded`. A
//! placed create keeps its charge. Any other gives it back: at once where it left no sandbox for
//! sure, else ([`Charged`]) once what became of every attempt is known, or no node may start one
//! any more. A kill gives back the charge of the run it ended, unless it ends what a failed create
//! left here, whose charge went back with the create. Warm stock holds the charge of its build,
//! which a take that failed and ended its stock gives back.
//!
//! No caller waits for a charge that goes back: [`QuotaGate::run`] adds up what each tenant's
//! counter is owed and sends it, and an acquire takes along what its tenant is owed, so a caller
//! that ends a sandbox to start another finds the room. What is lost on the way, and every sandbox
//! that ended without a kill, is corrected by the reap tenure holder's reconcile, which counts
//! what the nodes hold.
//!
//! When the derived state does not answer, or answers with a full counter nobody corrected in
//! time, the tenant's `redis_degrade` decides: `fail_closed` refuses `503`; `local_rate_limit`
//! admits from a token bucket in this replica (`local_bucket_capacity`, refilled at
//! `local_refill_per_second`), and an empty bucket answers `quota_exceeded`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_cp_derived::{Acquire, QuotaCounter};
use agentrun_cp_placement::worker::StockEnds;
use agentrun_error::PublicCode;
use agentrun_identity::{OperationId, SandboxId, TenantId};
use agentrun_internal_api::models::{QuotaMode, RedisDegradeMode, TenantPolicy};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::clock::Clock;
use crate::derived::AnyBackend;
use crate::error::{ApiError, Result};
use crate::metrics::API_METRICS;
use crate::placement::Placer;
use crate::policy::PolicyHolder;

const NANOS_PER_SEC: f64 = 1_000_000_000.0;

/// What a create holds of its tenant's quota.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a charge is kept or given back"]
pub enum Charge {
    /// Nothing: the tenant has no approximate quota, or a degraded admit took a local token.
    Nothing,
    /// Charges in the tenant's counter.
    Held {
        /// Whose counter.
        tenant: TenantId,
        /// How many.
        charges: u64,
    },
}

/// The sandbox IDs of failed creates, and of stock that takes lost, that a replica remembers, the
/// newest: a tenant that ends one of them gets no second charge back.
const REFUNDED: usize = 4_096;

/// The tenants a round of give-backs tells the derived state of at once.
const AT_ONCE: usize = 16;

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
    /// What the create may have left at the nodes.
    attempts: Vec<SandboxId>,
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
            attempts: Vec::new(),
        }
    }

    /// The create failed and may have left `attempts`, which its caller is told to delete: such a
    /// delete gives nothing back, since this charge goes back for all of them.
    pub fn failed(&mut self, attempts: &[SandboxId]) {
        self.attempts = attempts.to_vec();
    }

    /// The create is placed: its sandbox holds the charge.
    pub fn keep(mut self) {
        self.charge = Charge::Nothing;
    }

    /// The create left no sandbox for sure, or its sandbox holds a charge of its own.
    pub fn give_back(mut self) {
        let charge = std::mem::replace(&mut self.charge, Charge::Nothing);
        self.gate.release(charge);
    }
}

impl Drop for Charged {
    fn drop(&mut self) {
        let charge = std::mem::replace(&mut self.charge, Charge::Nothing);
        if charge == Charge::Nothing {
            return;
        }
        {
            let mut refunded = self.gate.refunded.lock();
            for attempt in &self.attempts {
                refunded.add(*attempt);
            }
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
            place.0.release(charge);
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
    /// What each tenant's counter is owed, not sent yet.
    owed: Mutex<AHashMap<TenantId, u64>>,
    /// Something is owed.
    owes: Notify,
    refunded: Mutex<Refunded>,
}

/// The newest sandbox IDs of failed creates and of lost stock whose charge went back, or will.
#[derive(Debug, Default)]
struct Refunded {
    ids: AHashSet<SandboxId>,
    order: VecDeque<SandboxId>,
}

impl Refunded {
    /// Remembers `sandbox`; false where it was remembered already.
    fn add(&mut self, sandbox: SandboxId) -> bool {
        if !self.ids.insert(sandbox) {
            return false;
        }
        self.order.push_back(sandbox);
        while self.order.len() > REFUNDED {
            if let Some(oldest) = self.order.pop_front() {
                self.ids.remove(&oldest);
            }
        }
        true
    }
}

impl QuotaGate {
    /// The gate over the replica's counters, its buckets judged by `clock`.
    pub fn new(counter: QuotaCounter<AnyBackend>, clock: Arc<dyn Clock>) -> Self {
        QuotaGate {
            counter,
            buckets: Mutex::new(AHashMap::new()),
            clock,
            waiting: AtomicUsize::new(0),
            owed: Mutex::default(),
            owes: Notify::new(),
            refunded: Mutex::default(),
        }
    }

    /// Takes `charges` for what `tenant` starts under `policy`, all or none, or refuses it.
    pub async fn acquire(
        &self,
        tenant: TenantId,
        policy: &TenantPolicy,
        charges: u64,
    ) -> Result<Charge> {
        if policy.quota_mode != QuotaMode::Approx || charges == 0 {
            return Ok(Charge::Nothing);
        }
        let returned = self.owed.lock().remove(&tenant).unwrap_or(0);
        let answer = self
            .counter
            .acquire(
                &tenant.to_string(),
                policy.quota_limit,
                policy.quota_margin,
                charges,
                returned,
            )
            .await;
        match answer {
            Ok(Acquire::Granted { .. }) => return Ok(Charge::Held { tenant, charges }),
            Ok(Acquire::Full) => {
                return Err(ApiError::refused(
                    PublicCode::QuotaExceeded,
                    "the tenant holds its quota of sandboxes",
                ));
            }
            Ok(Acquire::Uncounted) => {
                API_METRICS.quota_uncounted_total.inc();
                tracing::warn!(%tenant, "a full quota counter was not corrected in time: no admin worker counts");
            }
            Err(error) => {
                API_METRICS.quota_charges_left_total.add(returned);
                tracing::debug!(%tenant, %error, "the quota acquire failed");
            }
        }
        match policy.redis_degrade {
            RedisDegradeMode::FailClosed => Err(ApiError::refused(
                PublicCode::CapacityUnavailable,
                "the tenant's quota cannot be read now",
            )),
            RedisDegradeMode::LocalRateLimit if self.take_local(tenant, policy, charges) => {
                Ok(Charge::Nothing)
            }
            RedisDegradeMode::LocalRateLimit => Err(ApiError::refused(
                PublicCode::QuotaExceeded,
                "the tenant's quota cannot be read and its local budget is spent",
            )),
        }
    }

    /// Gives a charge back: what it was taken for did not start, or its sandbox holds another.
    pub fn release(&self, charge: Charge) {
        if let Charge::Held { tenant, charges } = charge {
            self.owe(tenant, charges);
        }
    }

    /// The run of `sandbox` ended now, by a kill of its tenant under `policy`: its charge goes
    /// back, unless it went back with the create that left it.
    pub fn ended(&self, sandbox: SandboxId, policy: &TenantPolicy) {
        if policy.quota_mode == QuotaMode::Approx && !self.refunded.lock().ids.contains(&sandbox) {
            self.owe(sandbox.tenant(), 1);
        }
    }

    /// The stock `sandbox` of a tenant under `policy` ended with the take that picked it, whether
    /// the replica sent that take itself or for an offer: the charge of its build goes back, once
    /// however often its node says so.
    pub fn lost(&self, sandbox: SandboxId, policy: &TenantPolicy) {
        if policy.quota_mode == QuotaMode::Approx && self.refunded.lock().add(sandbox) {
            self.owe(sandbox.tenant(), 1);
        }
    }

    fn owe(&self, tenant: TenantId, charges: u64) {
        *self.owed.lock().entry(tenant).or_default() += charges;
        self.owes.notify_one();
    }

    /// Sends what the counters are owed, one call for each tenant whatever came together. A call
    /// that fails is not repeated: whether it was applied is unknown, and the next reconcile
    /// corrects the count.
    pub async fn settle(&self) {
        let owed: Vec<(TenantId, u64)> = self.owed.lock().drain().collect();
        crate::push::each(owed, AT_ONCE, |(tenant, charges)| {
            let counter = self.counter.clone();
            async move {
                if let Err(error) = counter.give_back(&tenant.to_string(), charges).await {
                    API_METRICS.quota_charges_left_total.add(charges);
                    tracing::debug!(%tenant, charges, %error, "quota charges were not given back");
                }
            }
        })
        .await;
    }

    /// Gives back what is owed, for ever.
    pub async fn run(&self) {
        loop {
            self.owes.notified().await;
            self.settle().await;
        }
    }

    /// Takes `charges` tokens of `tenant`'s local bucket.
    fn take_local(&self, tenant: TenantId, policy: &TenantPolicy, charges: u64) -> bool {
        let wanted = charges as f64;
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
        if bucket.tokens >= wanted {
            bucket.tokens -= wanted;
            true
        } else {
            false
        }
    }
}

/// Gives back the charge of the stock that ended with the take of an offer, under the policy its
/// tenant has as it ends. A tenant whose policy the replica does not hold gets it back with the
/// next reconcile.
#[derive(Debug)]
pub struct StockCharges {
    gate: Arc<QuotaGate>,
    policies: Arc<PolicyHolder>,
}

impl StockCharges {
    /// The charges `gate` counts of the tenants in `policies`.
    pub fn new(gate: Arc<QuotaGate>, policies: Arc<PolicyHolder>) -> Self {
        StockCharges { gate, policies }
    }
}

impl StockEnds for StockCharges {
    fn stock_ended(&self, sandbox: SandboxId) {
        if let Some(policy) = self.policies.get(sandbox.tenant()) {
            self.gate.lost(sandbox, &policy);
        }
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
