//! The tenant policy snapshot a replica serves from, and the authorization of a tenant's request.
//!
//! The snapshot is the last known good one: only a strictly higher revision replaces it, or one of
//! another feed epoch, whose revisions do not compare. It never expires, so a store outage costs
//! freshness, never creates. A tenant's credential is
//! checked against its policy at every route: a revoked tenant, a credential of another epoch, and
//! a credential whose policy has not arrived each answer `403 forbidden`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::PublicCode;
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{TenantPolicy, TenantPolicySnapshot, TenantVirt};
use agentrun_scheduling::VirtRequirement;
use ahash::{AHashMap, AHashSet};
use arc_swap::ArcSwapOption;
use parking_lot::Mutex;

use crate::error::{ApiError, Result};
use crate::keyring::Credential;
use crate::metrics::REPLICA_METRICS;
use crate::profiles::WarmProfiles;

/// One installed snapshot, indexed by tenant.
#[derive(Debug)]
pub struct PolicyView {
    snapshot: TenantPolicySnapshot,
    by_tenant: AHashMap<TenantId, Arc<TenantPolicy>>,
    warm: WarmProfiles,
}

impl PolicyView {
    fn of(snapshot: TenantPolicySnapshot) -> Self {
        let by_tenant = snapshot
            .policies
            .iter()
            .filter_map(|policy| {
                TenantId::parse(&policy.tenant_id)
                    .ok()
                    .map(|tenant| (tenant, Arc::new(policy.clone())))
            })
            .collect();
        PolicyView {
            warm: WarmProfiles::of(&snapshot),
            snapshot,
            by_tenant,
        }
    }

    /// The snapshot's place in the store's feed.
    pub fn mark(&self) -> FeedMark {
        FeedMark::new(self.snapshot.epoch.clone(), self.snapshot.revision)
    }

    /// The whole snapshot, as the store answered it.
    pub fn snapshot(&self) -> &TenantPolicySnapshot {
        &self.snapshot
    }

    /// The tenants' warm profiles.
    pub fn warm(&self) -> &WarmProfiles {
        &self.warm
    }

    /// A tenant's policy.
    pub fn get(&self, tenant: TenantId) -> Option<&Arc<TenantPolicy>> {
        self.by_tenant.get(&tenant)
    }
}

/// The last known good policy snapshot.
#[derive(Debug, Default)]
pub struct PolicyHolder {
    view: ArcSwapOption<PolicyView>,
    /// When the store last vouched for the held snapshot: an instant, and how old its word was
    /// then. No request reads it.
    vouched: Mutex<Option<(Instant, Duration)>>,
    /// Whether the held snapshot came from a boot file too old to create or to sign by, and the
    /// store has not vouched for a snapshot since.
    expired: AtomicBool,
}

/// The kind of node a tenant's policy asks for.
pub fn virt_of(policy: &TenantPolicy) -> VirtRequirement {
    match policy.virt {
        TenantVirt::Any => VirtRequirement::Any,
        TenantVirt::Hardware => VirtRequirement::Hardware,
        TenantVirt::Pvm => VirtRequirement::Pvm,
    }
}

impl PolicyHolder {
    /// A holder with no snapshot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Installs `snapshot` when nothing is held, when its revision is strictly higher than the held
    /// one's, or when it is of another feed epoch: the store's database went back or was replaced,
    /// and what it holds now is what there is. Whether it was installed. The held revision answered
    /// again is vouched for; an older one says nothing of what is held.
    pub fn install(&self, snapshot: TenantPolicySnapshot) -> bool {
        let held = self.view.load();
        if let Some(held) = held.as_ref()
            && snapshot.epoch == held.snapshot.epoch
            && snapshot.revision <= held.snapshot.revision
        {
            if snapshot.revision == held.snapshot.revision {
                self.vouched_ago(Duration::ZERO);
            }
            return false;
        }
        self.view.store(Some(Arc::new(PolicyView::of(snapshot))));
        self.vouched_ago(Duration::ZERO);
        true
    }

    /// Notes that the store vouched for the held snapshot `ago`: its answer that nothing is newer,
    /// or the age of the file a boot took the snapshot from.
    pub fn vouched_ago(&self, ago: Duration) {
        if ago.is_zero() {
            self.expired.store(false, Ordering::Release);
        }
        *self.vouched.lock() = Some((Instant::now(), ago));
    }

    /// Notes that the held snapshot is too old to create a sandbox or sign a ticket by, until the
    /// store vouches for one: a revocation of all that time may not have reached it.
    pub fn expire(&self) {
        self.expired.store(true, Ordering::Release);
    }

    /// Whether the held snapshot is too old to create or to sign by.
    pub fn is_expired(&self) -> bool {
        self.expired.load(Ordering::Acquire)
    }

    /// How long ago, at `now`, the store last vouched for the held snapshot; none before the
    /// first.
    pub fn age_at(&self, now: Instant) -> Option<Duration> {
        let (at, ago) = (*self.vouched.lock())?;
        Some(now.saturating_duration_since(at).saturating_add(ago))
    }

    /// States the snapshot's age in the process's metrics.
    pub fn note_age(&self) {
        if let Some(age) = self.age_at(Instant::now()) {
            REPLICA_METRICS
                .policy_snapshot_age_seconds
                .set_duration(age);
        }
    }

    /// The held view.
    pub fn view(&self) -> Option<Arc<PolicyView>> {
        self.view.load_full()
    }

    /// The held snapshot's place in the store's feed.
    pub fn mark(&self) -> Option<FeedMark> {
        self.view.load().as_ref().map(|view| view.mark())
    }

    /// A tenant's policy.
    pub fn get(&self, tenant: TenantId) -> Option<Arc<TenantPolicy>> {
        self.view.load().as_ref()?.get(tenant).cloned()
    }
}

/// An authorized tenant caller.
#[derive(Clone, Debug)]
pub struct TenantCaller {
    /// The tenant.
    pub tenant: TenantId,
    /// The credential epoch its token was checked at.
    pub epoch: u64,
    /// The tenant's policy at the check.
    pub policy: Arc<TenantPolicy>,
}

/// Authorizes a credential on a tenant's route. `revoked` holds the tenants the configuration
/// revokes, which stop at once, before the store's policy says so.
pub fn authorize_tenant(
    credential: &Credential,
    policies: &PolicyHolder,
    revoked: &AHashSet<TenantId>,
) -> Result<TenantCaller> {
    match credential {
        Credential::Tenant { tenant, epoch } => {
            if revoked.contains(tenant) {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the tenant is revoked",
                ));
            }
            let Some(policy) = policies.get(*tenant) else {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the tenant's policy has not arrived",
                ));
            };
            if policy.revoked {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the tenant is revoked",
                ));
            }
            // The file's epoch ran ahead of the store's: an operator rotated the tenant's
            // tokens, and the store has not taken the new policy yet. The older tokens are gone
            // from this replica's table already. Below the store's epoch a token is revoked.
            if *epoch < policy.auth_epoch {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the credential belongs to another epoch",
                ));
            }
            Ok(TenantCaller {
                tenant: *tenant,
                epoch: *epoch,
                policy,
            })
        }
        Credential::PendingTenant { name } => Err(ApiError::refused(
            PublicCode::CapacityUnavailable,
            format!("tenant {name} waits for the control store to register it"),
        )),
        Credential::E2bKey { .. }
        | Credential::PendingE2bKey { .. }
        | Credential::Role(_)
        | Credential::Node(_) => Err(ApiError::refused(
            PublicCode::Unauthenticated,
            "the credential is not a tenant's",
        )),
    }
}

#[cfg(test)]
#[path = "policy.test.rs"]
mod tests;
