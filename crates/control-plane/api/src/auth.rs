//! Authorization at every route: the credential table, the configured revocations, the policy
//! snapshot and the tenants' limiters, each swapped whole by a reload.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_e2b::{E2bKey, KEY_HEADER, RateDecision, RateGroup};
use agentrun_error::PublicCode;
use agentrun_identity::{NodeId, TenantId};
use agentrun_tls::HopPeer;
use ahash::AHashSet;
use arc_swap::ArcSwap;
use axum::http::HeaderMap;

use crate::audit::Actor;
use crate::error::{ApiError, Result};
use crate::keyring::{Credential, Keyring, Role, bearer};
use crate::metrics::{API_METRICS, PlatformCaller};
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
    /// A platform caller on a TLS connection needs a certificate of the cell.
    certificates: bool,
}

impl Auth {
    /// Authorization over `tables`, `policies` and `rate`.
    pub fn new(tables: Tables, policies: Arc<PolicyHolder>, rate: Arc<TenantRate>) -> Self {
        Auth {
            tables: ArcSwap::from_pointee(tables),
            policies,
            rate,
            certificates: false,
        }
    }

    /// Refuses the token of a platform caller whose TLS connection shows no certificate of the
    /// cell, where `required`: the listener serves tenants too, so it asks nobody for one, and a
    /// token that leaked is of no use from the outside.
    pub fn with_platform_certificates(mut self, required: bool) -> Self {
        self.certificates = required;
        self
    }

    /// Checks the connection a platform caller's token came on.
    fn carries(&self, caller: PlatformCaller, peer: Option<&HopPeer>) -> Result<()> {
        // A connection that nobody described is one that proves nothing.
        let proven = match peer {
            Some(peer) => caller.role().admitted(peer),
            None => !self.certificates,
        };
        if proven {
            return Ok(());
        }
        API_METRICS
            .platform_calls_without_certificate_total
            .with(caller)
            .inc();
        if !self.certificates {
            return Ok(());
        }
        Err(ApiError::refused(
            PublicCode::Forbidden,
            "this credential needs a client certificate",
        ))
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

    /// Whose token a request carries, whatever it is good for.
    pub fn actor(&self, headers: &HeaderMap) -> Actor {
        let tables = self.tables.load();
        let token = bearer(headers).or_else(|| Some(headers.get(KEY_HEADER)?.as_bytes()));
        let Some((credential, place)) = token.and_then(|token| tables.keyring.place(token)) else {
            return Actor::UNKNOWN;
        };
        let (kind, id) = match credential {
            Credential::Tenant { tenant, .. } | Credential::E2bKey { tenant, .. } => {
                ("tenant", Some(tenant.to_string()))
            }
            Credential::PendingTenant { name } | Credential::PendingE2bKey { name } => {
                ("tenant", Some(name.clone()))
            }
            Credential::Role(role) => (role.as_str(), None),
            Credential::Node(node) => ("node", Some(node.to_string())),
        };
        Actor {
            kind,
            id,
            credential: Some(place),
        }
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
    pub fn role(
        &self,
        headers: &HeaderMap,
        peer: Option<&HopPeer>,
        roles: &[Role],
    ) -> Result<Role> {
        let credential = self.tables.load().keyring.authenticate_headers(headers)?;
        match credential {
            Credential::Role(role) if roles.contains(&role) => {
                self.carries(role.into(), peer).map(|()| role)
            }
            _ => Err(ApiError::refused(
                PublicCode::Forbidden,
                "the credential does not reach this route",
            )),
        }
    }

    /// The node a request's identity token proves.
    pub fn node(&self, headers: &HeaderMap, peer: Option<&HopPeer>) -> Result<NodeId> {
        let credential = self.tables.load().keyring.authenticate_headers(headers)?;
        match credential {
            Credential::Node(node) => self.carries(PlatformCaller::Node, peer).map(|()| node),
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
