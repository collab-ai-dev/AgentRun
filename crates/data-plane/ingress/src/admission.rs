//! Admission of relays, after a request's ticket was checked: a bound for the replica, and shares
//! of it for each tenant and each sandbox. A long answer or a WebSocket keeps its place until it
//! ends, so without shares one tenant takes every place of a replica and keeps it.
//!
//! Every count is local to the replica: no request waits for another process to be admitted.
//!
//! | Bound | Refuses a relay when |
//! |---|---|
//! | Replica | [`AdmissionBounds::relays`] are open |
//! | Tenant | As many as [`AdmissionBounds::share_from`] are open, and the tenant has [`AdmissionBounds::tenant_share`] of them |
//! | Sandbox | The sandbox has [`AdmissionBounds::sandbox`] |
//!
//! A place once given is never taken back. So a tenant alone may take all below `share_from`, and
//! what is above stays for the others.

use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::{SandboxId, TenantId};
use agentrun_metrics::LabelSet;
use ahash::{AHashMap, RandomState};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

use crate::metrics::METRICS;

const SHARDS: usize = 64;

/// The bounds of a replica's relays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdmissionBounds {
    /// Relays of the replica.
    pub relays: usize,
    /// Below so many no tenant has a bound.
    pub share_from: usize,
    /// Relays of one tenant from there on.
    pub tenant_share: usize,
    /// Relays of one sandbox, always.
    pub sandbox: usize,
}

/// The bound that refused a relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "bound")]
pub enum AdmissionBound {
    /// The replica's.
    Replica,
    /// The tenant's share.
    Tenant,
    /// The sandbox's.
    Sandbox,
}

/// How many relays each key has. A key without one is not in the table, so the table is bounded by
/// the relays.
#[derive(Debug)]
struct Shares<K> {
    shards: Vec<CachePadded<Mutex<AHashMap<K, usize>>>>,
    hasher: RandomState,
}

impl<K: Copy + Eq + Hash> Shares<K> {
    fn new() -> Self {
        Shares {
            shards: (0..SHARDS).map(|_| CachePadded::default()).collect(),
            hasher: RandomState::new(),
        }
    }

    fn shard(&self, key: &K) -> &Mutex<AHashMap<K, usize>> {
        let index = usize::try_from(self.hasher.hash_one(key) % SHARDS as u64).unwrap_or(0);
        &self.shards[index]
    }

    /// Counts one more of `key` unless it has `bound`.
    fn add(&self, key: K, bound: usize) -> bool {
        let mut shard = self.shard(&key).lock();
        let count = shard.entry(key).or_insert(0);
        if *count >= bound {
            if *count == 0 {
                shard.remove(&key);
            }
            return false;
        }
        *count += 1;
        true
    }

    fn subtract(&self, key: K) {
        let mut shard = self.shard(&key).lock();
        if let Some(count) = shard.get_mut(&key) {
            *count -= 1;
            if *count == 0 {
                shard.remove(&key);
            }
        }
    }

    #[cfg(test)]
    fn keys(&self) -> usize {
        self.shards.iter().map(|shard| shard.lock().len()).sum()
    }
}

/// The relays of a replica.
#[derive(Debug)]
pub struct Admission {
    bounds: AdmissionBounds,
    open: CachePadded<AtomicUsize>,
    tenants: Shares<TenantId>,
    sandboxes: Shares<SandboxId>,
}

/// A place of a relay, until it drops.
#[derive(Debug)]
pub struct RelayPermit {
    admission: Arc<Admission>,
    tenant: TenantId,
    sandbox: SandboxId,
}

impl Admission {
    /// No relay yet.
    pub fn new(bounds: AdmissionBounds) -> Arc<Self> {
        let limit = i64::try_from(bounds.relays).unwrap_or(i64::MAX);
        METRICS.relay_limit.set(limit);
        Arc::new(Admission {
            bounds,
            open: CachePadded::new(AtomicUsize::new(0)),
            tenants: Shares::new(),
            sandboxes: Shares::new(),
        })
    }

    /// A place for a relay to `sandbox`, or the bound that has none.
    pub fn admit(self: &Arc<Self>, sandbox: SandboxId) -> Result<RelayPermit, AdmissionBound> {
        self.take(sandbox).inspect_err(|bound| {
            METRICS.admission_refusals_total.with(*bound).inc();
        })
    }

    fn take(self: &Arc<Self>, sandbox: SandboxId) -> Result<RelayPermit, AdmissionBound> {
        let bounds = &self.bounds;
        let before = self.open.fetch_add(1, Ordering::Relaxed);
        let give_back = || {
            self.open.fetch_sub(1, Ordering::Relaxed);
        };
        if before >= bounds.relays {
            give_back();
            return Err(AdmissionBound::Replica);
        }
        let tenant = sandbox.tenant();
        let share = if before >= bounds.share_from {
            bounds.tenant_share
        } else {
            usize::MAX
        };
        if !self.tenants.add(tenant, share) {
            give_back();
            return Err(AdmissionBound::Tenant);
        }
        if !self.sandboxes.add(sandbox, bounds.sandbox) {
            self.tenants.subtract(tenant);
            give_back();
            return Err(AdmissionBound::Sandbox);
        }
        METRICS.relays.inc();
        Ok(RelayPermit {
            admission: Arc::clone(self),
            tenant,
            sandbox,
        })
    }

    /// The relays that hold a place.
    pub fn open(&self) -> usize {
        self.open.load(Ordering::Relaxed)
    }
}

impl Drop for RelayPermit {
    fn drop(&mut self) {
        self.admission.sandboxes.subtract(self.sandbox);
        self.admission.tenants.subtract(self.tenant);
        self.admission.open.fetch_sub(1, Ordering::Relaxed);
        METRICS.relays.dec();
    }
}

#[cfg(test)]
#[path = "admission.test.rs"]
mod tests;
