//! Authorization at every route: the credential table, the configured revocations, the policy
//! snapshot and the tenants' limiters, each swapped whole by a reload.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_e2b::{E2bKey, RateDecision, RateGroup};
use agentrun_error::PublicCode;
use agentrun_identity::{NodeId, TenantId};
use ahash::AHashSet;
use arc_swap::ArcSwap;
use axum::http::HeaderMap;

use crate::error::{ApiError, Result};
use crate::keyring::{Credential, Keyring, Role};
use crate::policy::{PolicyHolder, TenantCaller, authorize_tenant};
use crate::rate::{Crowded, InFlight, TenantRate};

/// What a request is told to wait that found too many open.
const CROWDED_RETRY: Duration = Duration::from_secs(1);

/// What a reload installs whole.
#[derive(Debug, Default)]
pub struct Tables {
    /// Every token that authenticates someone.
    pub keyring: Keyring,
    /// The tenants the configuration revokes.
    pub revoked: AHashSet<TenantId>,
}

/// The authorization state of a replica.
#[derive(Debug)]
pub struct Auth {
    tables: ArcSwap<Tables>,
    policies: Arc<PolicyHolder>,
    rate: Arc<TenantRate>,
}

impl Auth {
    /// Authorization over `tables`, `policies` and `rate`.
    pub fn new(tables: Tables, policies: Arc<PolicyHolder>, rate: Arc<TenantRate>) -> Self {
        Auth {
            tables: ArcSwap::from_pointee(tables),
            policies,
            rate,
        }
    }

    /// Installs a reload's tables.
    pub fn install(&self, tables: Tables) {
        self.tables.store(Arc::new(tables));
    }

    /// The installed tables.
    pub fn tables(&self) -> Arc<Tables> {
        self.tables.load_full()
    }

    /// The policy snapshot.
    pub fn policies(&self) -> &Arc<PolicyHolder> {
        &self.policies
    }

    /// The limiters.
    pub fn rate(&self) -> &Arc<TenantRate> {
        &self.rate
    }

    /// The tenant a request's bearer proves, authorized against its policy.
    pub fn tenant(&self, headers: &HeaderMap) -> Result<TenantCaller> {
        let tables = self.tables.load();
        let credential = tables.keyring.authenticate_headers(headers)?;
        authorize_tenant(&credential, &self.policies, &tables.revoked)
    }

    /// The tenant `key` opens the E2B facade for, authorized against its policy; none where the key is
    /// nobody's.
    pub fn facade_tenant(&self, key: &E2bKey) -> Result<Option<TenantCaller>> {
        let tables = self.tables.load();
        match tables.keyring.authenticate(key.as_bytes()) {
            Some(Credential::E2bKey { tenant, epoch }) => authorize_tenant(
                &Credential::Tenant { tenant, epoch },
                &self.policies,
                &tables.revoked,
            )
            .map(Some),
            Some(Credential::PendingE2bKey { name }) => authorize_tenant(
                &Credential::PendingTenant { name },
                &self.policies,
                &tables.revoked,
            )
            .map(Some),
            _ => Ok(None),
        }
    }

    /// Authorizes an already authenticated tenant (a caller of the E2B facade).
    pub fn tenant_of(&self, tenant: TenantId, epoch: u64) -> Result<TenantCaller> {
        let tables = self.tables.load();
        authorize_tenant(
            &Credential::Tenant { tenant, epoch },
            &self.policies,
            &tables.revoked,
        )
    }

    /// Admits a request of one of `roles`: no or a wrong credential is `401`, another role's `403`.
    pub fn role(&self, headers: &HeaderMap, roles: &[Role]) -> Result<Role> {
        let credential = self.tables.load().keyring.authenticate_headers(headers)?;
        match credential {
            Credential::Role(role) if roles.contains(&role) => Ok(role),
            _ => Err(ApiError::refused(
                PublicCode::Forbidden,
                "the credential does not reach this route",
            )),
        }
    }

    /// The node a request's identity token proves.
    pub fn node(&self, headers: &HeaderMap) -> Result<NodeId> {
        let credential = self.tables.load().keyring.authenticate_headers(headers)?;
        match credential {
            Credential::Node(node) => Ok(node),
            _ => Err(ApiError::refused(
                PublicCode::Forbidden,
                "the credential is not a node's",
            )),
        }
    }

    /// A place for one request of `tenant` among those that are open.
    pub fn enter(&self, tenant: TenantId, group: RateGroup) -> Result<InFlight> {
        let (code, words) = match self.rate.enter(tenant, group) {
            Ok(place) => return Ok(place),
            Err(Crowded::Tenant) => (
                PublicCode::RateLimited,
                "the tenant has too many requests open",
            ),
            Err(Crowded::Replica) => (
                PublicCode::CapacityUnavailable,
                "the server has too many requests open",
            ),
        };
        Err(ApiError::refused(code, words).with_retry_after(CROWDED_RETRY))
    }

    /// Checks one request of `tenant` against its budget.
    pub fn check_rate(&self, tenant: TenantId, group: RateGroup) -> RateDecision {
        self.rate.check(tenant, group)
    }
}
