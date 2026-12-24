//! The network policy versions creates name, by tenant: each one's state and content digest, never
//! its content.
//!
//! A version never changes its content, so a digest read once is right for good; only the state
//! moves, from active to retired to revoked. The store numbers each tenant's changes. A replica
//! holds of a tenant (a **scope**) the versions its creates named and the number up to which it
//! has seen the changes: a change of another version is skipped, so a tenant of thousands of
//! versions costs a replica those in use.
//!
//! A create resolves its references here. What the scope does not know is asked in one call that
//! names every missing reference. What it knows costs no call while the scope is fresh. The scopes
//! in use are kept fresh by one task; a scope nobody used for a while costs nothing, and the next
//! create that names it asks for its changes first. While the store does not answer, what is
//! known goes on: an active version starts, a retired one is refused.
//!
//! The version a tenant's policy names as its ceiling belongs to every start of the tenant, a
//! resume on the node that holds the sandbox included, so it is known before the first of them:
//! the task reads the ceilings of every policy, used or not, and the boot snapshot file keeps
//! them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_error::PublicCode;
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    NetworkPolicyCursor, NetworkPolicyMetadata, NetworkPolicyPin, NetworkPolicyRecord,
    NetworkPolicyReference, NetworkPolicySyncMode, NetworkPolicySyncRequest,
    NetworkPolicySyncResponse, NetworkPolicyVersionState,
};
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use http::Method;
use parking_lot::Mutex;
use tokio::sync::Semaphore;

use crate::clock::Clock;
use crate::error::{ApiError, Result};
use crate::policy::{PolicyHolder, PolicyView};
use crate::push::each;
use crate::store::{StoreClient, encode};

/// The tenants whose versions are held. Past it the scope used longest ago goes.
const SCOPES_MAX: usize = 1_024;

/// The versions held of a tenant. Past it the scope begins again with what is asked now.
const VERSIONS_MAX: usize = 256;

/// References of one call, as the store takes them.
const REFERENCES_MAX: usize = 16;

/// Changes of one answer.
const CHANGES_PAGE: u64 = 128;

/// Tenants whose unknown versions are asked for at once. A tenant has one call at a time, so one
/// that invents references does not take the store from the others.
const FETCHES_MAX: usize = 8;

/// How old a scope's last sync may be for a create to use the scope as it is.
pub const FRESH: Duration = Duration::from_secs(5);

/// How old a scope's last sync is when the task syncs it again.
const RENEW: Duration = Duration::from_secs(3);

/// How long after its last use a scope is kept fresh.
const IN_USE: Duration = Duration::from_secs(60);

/// How long a create waits for the changes of a scope that is not fresh, before it uses what the
/// scope holds.
const CHANGES_WAIT: Duration = Duration::from_secs(1);

/// How often the task looks for scopes to sync, and the scopes of one round and at once.
const ROUND: Duration = Duration::from_secs(1);
const ROUND_SCOPES: usize = 256;
const ROUND_AT_ONCE: usize = 8;

/// How long after the task asked for a ceiling it asks again, where the store named none.
const ASK_CEILING_AGAIN: Duration = Duration::from_secs(30);

type Name = (String, String);

#[derive(Debug, Default)]
struct Versions {
    /// The feed's epoch and the change up to which the held versions are right.
    seen: Option<(agentrun_identity::Uuid, u64)>,
    held: AHashMap<Name, NetworkPolicyMetadata>,
}

impl Versions {
    /// Puts what `answer` says into the scope. `named` are the versions it was asked for.
    fn apply(&mut self, answer: &NetworkPolicySyncResponse) {
        let epoch = answer.cursor.epoch;
        // A baseline is over at its watermark for a reader that wants no version it did not name.
        let to = match answer.cursor.mode {
            NetworkPolicySyncMode::Baseline => answer.cursor.watermark,
            NetworkPolicySyncMode::Changes => answer.cursor.after,
        };
        if answer.reset || self.seen.is_some_and(|(seen, _)| seen != epoch) {
            // The numbering began again, or the changes since are gone: nothing held is known to
            // be right.
            self.held.clear();
            self.seen = Some((epoch, to));
        }
        for changed in &answer.changes {
            if let Some(held) = self.held.get_mut(&name_of(&changed.reference))
                && held.revision <= changed.revision
            {
                *held = changed.clone();
            }
        }
        if !answer.required.is_empty() && self.held.len() + answer.required.len() > VERSIONS_MAX {
            self.held.clear();
        }
        for record in &answer.required {
            let metadata = &record.metadata;
            let held = self
                .held
                .entry(name_of(&metadata.reference))
                .or_insert_with(|| metadata.clone());
            if held.revision < metadata.revision {
                *held = metadata.clone();
            }
        }
        let seen = self.seen.map_or(to, |(_, seen)| seen);
        // A version this answer brings is right at the answer's number. Where a later answer came
        // first, its changes were skipped for this version: they are read again.
        let next = if answer.required.is_empty() {
            seen.max(to)
        } else {
            seen.min(to)
        };
        self.seen = Some((epoch, next));
    }

    /// The held versions of a scope that has no number yet: the changes do not name them, so the
    /// store is asked for them by name.
    fn unnumbered(&self) -> Vec<NetworkPolicyReference> {
        match self.seen {
            Some(_) => Vec::new(),
            None => self.held.values().map(|m| m.reference.clone()).collect(),
        }
    }

    fn cursor(&self, tenant: TenantId) -> Option<NetworkPolicyCursor> {
        self.seen.map(|(epoch, after)| NetworkPolicyCursor {
            tenant_id: tenant.to_string(),
            epoch,
            mode: NetworkPolicySyncMode::Changes,
            after,
            watermark: after,
        })
    }
}

#[derive(Debug)]
struct Scope {
    versions: Mutex<Versions>,
    /// Held by the create that asks the store for this tenant: the others wait for what it learns.
    asking: tokio::sync::Mutex<()>,
    /// When its last use, its last sync and its last failed sync began, on the replica's clock.
    used_ns: AtomicU64,
    synced_ns: AtomicU64,
    failed_ns: AtomicU64,
}

impl Scope {
    /// A scope that knows its tenant's `ceiling` at the most, used at `now`.
    fn new(ceiling: Option<&NetworkPolicyMetadata>, now: u64) -> Self {
        let versions = Versions {
            seen: None,
            held: ceiling
                .into_iter()
                .map(|known| (name_of(&known.reference), known.clone()))
                .collect(),
        };
        Scope {
            versions: Mutex::new(versions),
            asking: tokio::sync::Mutex::default(),
            used_ns: AtomicU64::new(now),
            synced_ns: AtomicU64::new(0),
            failed_ns: AtomicU64::new(0),
        }
    }
}

/// The ceilings of the tenants' policies.
#[derive(Debug, Default)]
struct Ceilings {
    /// Which policies name them.
    of: Option<FeedMark>,
    named: AHashMap<TenantId, NetworkPolicyReference>,
    known: AHashMap<TenantId, NetworkPolicyMetadata>,
    /// When the task last asked for one that is not known, on the replica's clock.
    asked_ns: AHashMap<TenantId, u64>,
    /// How often `known` changed.
    changes: u64,
}

impl Ceilings {
    /// Takes the ceilings of the policies `view` in place of the ones before.
    fn of_policies(&mut self, view: &PolicyView) {
        let mark = view.mark();
        if self.of.as_ref() == Some(&mark) {
            return;
        }
        self.of = Some(mark);
        self.named = view
            .snapshot()
            .policies
            .iter()
            .filter_map(|policy| {
                let tenant = TenantId::parse(&policy.tenant_id).ok()?;
                Some((tenant, policy.network_ceiling.clone()?))
            })
            .collect();
        let (named, before) = (&self.named, self.known.len());
        self.known
            .retain(|tenant, known| named.get(tenant) == Some(&known.reference));
        self.changes += u64::from(self.known.len() != before);
        self.asked_ns.clear();
    }

    /// Notes what the store says of a tenant's ceiling. An answer that is older than what is known
    /// changes nothing.
    fn learn(&mut self, tenant: TenantId, metadata: &NetworkPolicyMetadata) {
        if self.named.get(&tenant) != Some(&metadata.reference) {
            return;
        }
        let newer = |known: &NetworkPolicyMetadata| {
            known.catalog_epoch != metadata.catalog_epoch || known.revision < metadata.revision
        };
        if self.known.get(&tenant).is_none_or(newer) {
            self.known.insert(tenant, metadata.clone());
            self.changes += 1;
        }
    }

    /// The ceilings that are not known and were not asked for a moment ago, noted as asked for.
    fn unknown(&mut self, now: u64, most: usize) -> Vec<(TenantId, NetworkPolicyReference)> {
        let mut unknown: Vec<_> =
            self.named
                .iter()
                .filter(|(tenant, _)| {
                    !self.known.contains_key(*tenant)
                        && self.asked_ns.get(*tenant).is_none_or(|asked| {
                            now.saturating_sub(*asked) >= nanos(ASK_CEILING_AGAIN)
                        })
                })
                .map(|(tenant, reference)| (*tenant, reference.clone()))
                .collect();
        unknown.sort_by_key(|(tenant, _)| *tenant);
        unknown.truncate(most);
        for (tenant, _) in &unknown {
            self.asked_ns.insert(*tenant, now);
        }
        unknown
    }
}

/// The network policy versions a replica knows.
#[derive(Debug)]
pub struct PolicyCatalog {
    store: Arc<StoreClient>,
    clock: Arc<dyn Clock>,
    ceilings: Mutex<Ceilings>,
    scopes: Mutex<AHashMap<TenantId, Arc<Scope>>>,
    fetches: Semaphore,
}

fn name_of(reference: &NetworkPolicyReference) -> Name {
    (reference.policy_id.clone(), reference.version.clone())
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

impl PolicyCatalog {
    /// A catalog that knows nothing yet.
    pub fn new(store: Arc<StoreClient>, clock: Arc<dyn Clock>) -> Self {
        PolicyCatalog {
            store,
            clock,
            ceilings: Mutex::default(),
            scopes: Mutex::default(),
            fetches: Semaphore::new(FETCHES_MAX),
        }
    }

    /// The tenants whose versions are held.
    pub fn scopes(&self) -> usize {
        self.scopes.lock().len()
    }

    /// The scope of `tenant`, used now.
    fn scope(&self, tenant: TenantId) -> Arc<Scope> {
        let now = self.clock.monotonic_ns();
        let mut scopes = self.scopes.lock();
        if let Some(scope) = scopes.get(&tenant) {
            scope.used_ns.store(now, Ordering::Relaxed);
            return Arc::clone(scope);
        }
        if scopes.len() >= SCOPES_MAX
            && let Some(idle) = scopes
                .iter()
                .min_by_key(|(_, scope)| scope.used_ns.load(Ordering::Relaxed))
                .map(|(tenant, _)| *tenant)
        {
            scopes.remove(&idle);
        }
        let scope = Arc::new(Scope::new(self.ceilings.lock().known.get(&tenant), now));
        scopes.insert(tenant, Arc::clone(&scope));
        scope
    }

    /// The ceilings that are known, and how often they changed: what the boot snapshot file keeps.
    pub fn ceilings(&self) -> (Vec<NetworkPolicyMetadata>, u64) {
        let ceilings = self.ceilings.lock();
        let mut known: Vec<_> = ceilings.known.values().cloned().collect();
        known.sort_by(|a, b| a.tenant_id.cmp(&b.tenant_id));
        (known, ceilings.changes)
    }

    /// Takes the ceilings a replica kept, for the policies `view` it kept with them.
    pub fn restore(&self, view: &PolicyView, kept: &[NetworkPolicyMetadata]) {
        let mut ceilings = self.ceilings.lock();
        ceilings.of_policies(view);
        for metadata in kept {
            if let Ok(tenant) = TenantId::parse(&metadata.tenant_id) {
                ceilings.learn(tenant, metadata);
            }
        }
    }

    /// The pins of `tenant`'s `references`, in their order: each version exists and is active.
    pub async fn pins(
        &self,
        tenant: TenantId,
        references: &[NetworkPolicyReference],
    ) -> Result<Vec<NetworkPolicyPin>> {
        if references.is_empty() {
            return Ok(Vec::new());
        }
        let scope = self.scope(tenant);
        if missing(&scope, references).is_empty() && self.is_stale(&scope) {
            self.freshen(tenant, &scope).await;
        }
        // The changes may have said that the numbering began again, and nothing is known.
        if !missing(&scope, references).is_empty() {
            let _asking = scope.asking.lock().await;
            let missing = missing(&scope, references);
            self.fetch(tenant, &scope, &missing).await?;
        }
        let held = scope.versions.lock();
        references
            .iter()
            .map(|reference| match held.held.get(&name_of(reference)) {
                Some(known) if known.state == NetworkPolicyVersionState::Active => {
                    Ok(NetworkPolicyPin {
                        reference: reference.clone(),
                        content_digest: known.content_digest.clone(),
                    })
                }
                Some(_) => Err(not_active(reference)),
                None => Err(ApiError::refused(
                    PublicCode::NotFound,
                    format!(
                        "the network policy {}@{} does not exist",
                        reference.policy_id, reference.version
                    ),
                )),
            })
            .collect()
    }

    /// Asks the store for `missing`, in as few calls as it takes. The caller's own time bounds the
    /// wait.
    async fn fetch(
        &self,
        tenant: TenantId,
        scope: &Scope,
        missing: &[NetworkPolicyReference],
    ) -> Result<()> {
        if missing.is_empty() {
            return Ok(());
        }
        let Ok(_permit) = self.fetches.acquire().await else {
            return Err(ApiError::refused(
                PublicCode::CapacityUnavailable,
                "the replica reads no more network policies",
            ));
        };
        for some in missing.chunks(REFERENCES_MAX) {
            let brought = self.sync(tenant, scope, some.to_vec()).await?;
            for reference in some {
                if brought.contains(reference) {
                    continue;
                }
                // The feed names no revoked version: it is one, or there is none.
                if self.record(tenant, reference).await?.is_some() {
                    return Err(not_active(reference));
                }
            }
        }
        Ok(())
    }

    async fn record(
        &self,
        tenant: TenantId,
        reference: &NetworkPolicyReference,
    ) -> Result<Option<NetworkPolicyRecord>> {
        let path = InternalPath::new("/internal/v1/tenants")
            .segment(tenant)
            .fixed("network-policies")
            .segment(&reference.policy_id)
            .fixed("versions")
            .segment(&reference.version);
        self.store.find(&path).await
    }

    /// Whether nobody kept the scope fresh, nor failed to a moment ago.
    fn is_stale(&self, scope: &Scope) -> bool {
        let now = self.clock.monotonic_ns();
        let lately = |at: &AtomicU64| now.saturating_sub(at.load(Ordering::Relaxed)) < nanos(FRESH);
        !lately(&scope.synced_ns)
            && (scope.failed_ns.load(Ordering::Relaxed) == 0 || !lately(&scope.failed_ns))
    }

    /// Reads the changes of a scope nobody kept fresh, for a short while at most: what the scope
    /// holds is used where the store does not answer.
    async fn freshen(&self, tenant: TenantId, scope: &Scope) {
        let began = self.clock.monotonic_ns();
        let asked = async {
            let _asking = scope.asking.lock().await;
            if self.is_stale(scope) {
                let unnumbered = scope.versions.lock().unnumbered();
                self.sync(tenant, scope, unnumbered).await?;
            }
            Ok::<_, ApiError>(())
        };
        if !matches!(tokio::time::timeout(CHANGES_WAIT, asked).await, Ok(Ok(()))) {
            scope.failed_ns.store(began.max(1), Ordering::Relaxed);
            tracing::info!(%tenant, "the store did not say what changed of a tenant's network policies: what is known of them is used");
        }
    }

    /// The changes since the scope's number, and `required`; those of `required` the store named.
    async fn sync(
        &self,
        tenant: TenantId,
        scope: &Scope,
        required: Vec<NetworkPolicyReference>,
    ) -> Result<Vec<NetworkPolicyReference>> {
        let began = self.clock.monotonic_ns();
        let mut request = NetworkPolicySyncRequest {
            tenant_id: tenant.to_string(),
            cursor: scope.versions.lock().cursor(tenant),
            limit: CHANGES_PAGE,
            required,
        };
        let mut brought = Vec::new();
        loop {
            let (_, answer): (_, NetworkPolicySyncResponse) = self
                .store
                .call(
                    Method::POST,
                    &InternalPath::new("/internal/v1/network-policy-catalog:sync"),
                    Some(encode("policy sync", &request)?),
                )
                .await?;
            // A baseline's further pages name versions nobody here asked for.
            let more = answer.has_more && answer.cursor.mode == NetworkPolicySyncMode::Changes;
            let cursor = {
                let mut versions = scope.versions.lock();
                versions.apply(&answer);
                self.learn_ceiling(tenant, &versions);
                versions.cursor(tenant)
            };
            brought.extend(answer.required.into_iter().map(|r| r.metadata.reference));
            if !more {
                scope.synced_ns.store(began, Ordering::Relaxed);
                return Ok(brought);
            }
            request.cursor = cursor;
            request.required = Vec::new();
        }
    }

    /// Notes what `versions` says of the tenant's ceiling.
    fn learn_ceiling(&self, tenant: TenantId, versions: &Versions) {
        let mut ceilings = self.ceilings.lock();
        let held = ceilings
            .named
            .get(&tenant)
            .and_then(|reference| versions.held.get(&name_of(reference)));
        if let Some(held) = held {
            ceilings.learn(tenant, held);
        }
    }

    /// A version this replica wrote: the store's own answer.
    pub fn wrote(&self, metadata: &NetworkPolicyMetadata) {
        let Ok(tenant) = TenantId::parse(&metadata.tenant_id) else {
            return;
        };
        self.ceilings.lock().learn(tenant, metadata);
        let Some(scope) = self.scopes.lock().get(&tenant).cloned() else {
            return;
        };
        let mut versions = scope.versions.lock();
        if let Some(held) = versions.held.get_mut(&name_of(&metadata.reference))
            && held.revision < metadata.revision
        {
            *held = metadata.clone();
        }
    }

    /// Syncs the scopes in use whose last sync is a while ago, the oldest first.
    pub async fn round(self: &Arc<Self>) {
        let now = self.clock.monotonic_ns();
        let mut due: Vec<(u64, TenantId, Arc<Scope>)> = self
            .scopes
            .lock()
            .iter()
            .filter_map(|(tenant, scope)| {
                let synced = scope.synced_ns.load(Ordering::Relaxed);
                let used = scope.used_ns.load(Ordering::Relaxed);
                (now.saturating_sub(used) < nanos(IN_USE)
                    && now.saturating_sub(synced) >= nanos(RENEW))
                .then(|| (synced, *tenant, Arc::clone(scope)))
            })
            .collect();
        due.sort_by_key(|(synced, tenant, _)| (*synced, *tenant));
        due.truncate(ROUND_SCOPES);
        each(due, ROUND_AT_ONCE, |(_, tenant, scope)| {
            let this = Arc::clone(self);
            async move {
                let began = this.clock.monotonic_ns();
                let asked = this.sync(tenant, &scope, Vec::new());
                match tokio::time::timeout(CHANGES_WAIT, asked).await {
                    Ok(Ok(_)) => {}
                    failed => {
                        // The creates of the next seconds do not wait for the same answer.
                        scope.failed_ns.store(began.max(1), Ordering::Relaxed);
                        tracing::debug!(%tenant, ?failed, "a tenant's network policies were not synced");
                    }
                }
            }
        })
        .await;
    }

    /// Reads the ceilings of the policies `view` that are not known, some of them a round.
    pub async fn read_ceilings(self: &Arc<Self>, view: &PolicyView) {
        let unknown = {
            let mut ceilings = self.ceilings.lock();
            ceilings.of_policies(view);
            ceilings.unknown(self.clock.monotonic_ns(), ROUND_SCOPES)
        };
        each(unknown, ROUND_AT_ONCE, |(tenant, reference)| {
            let this = Arc::clone(self);
            async move {
                // A tenant that starts nothing takes no scope from one that does.
                let used = this.scopes.lock().get(&tenant).cloned();
                let scope = used.unwrap_or_else(|| Arc::new(Scope::new(None, 0)));
                this.learn_ceiling(tenant, &scope.versions.lock());
                if missing(&scope, std::slice::from_ref(&reference)).is_empty() {
                    return;
                }
                let asked = this.sync(tenant, &scope, vec![reference.clone()]);
                match tokio::time::timeout(CHANGES_WAIT, asked).await {
                    Ok(Ok(named)) if named.is_empty() => tracing::warn!(
                        %tenant,
                        policy = %reference.policy_id,
                        version = %reference.version,
                        "the ceiling a tenant's policy names is revoked or does not exist: every start of the tenant is refused"
                    ),
                    Ok(Ok(_)) => {}
                    failed => {
                        tracing::debug!(%tenant, ?failed, "a tenant's ceiling was not read");
                    }
                }
            }
        })
        .await;
    }

    /// Keeps the scopes in use fresh, and the ceilings of `policies` known. It never ends.
    pub async fn follow(self: Arc<Self>, policies: Arc<PolicyHolder>) {
        loop {
            tokio::time::sleep(ROUND).await;
            if let Some(view) = policies.view() {
                self.read_ceilings(&view).await;
            }
            self.round().await;
        }
    }
}

fn missing(scope: &Scope, references: &[NetworkPolicyReference]) -> Vec<NetworkPolicyReference> {
    let versions = scope.versions.lock();
    let mut missing: Vec<NetworkPolicyReference> = Vec::new();
    for reference in references {
        if !versions.held.contains_key(&name_of(reference)) && !missing.contains(reference) {
            missing.push(reference.clone());
        }
    }
    missing
}

fn not_active(reference: &NetworkPolicyReference) -> ApiError {
    ApiError::refused(
        PublicCode::LifecycleConflict,
        format!(
            "the network policy {}@{} is not active",
            reference.policy_id, reference.version
        ),
    )
}

#[cfg(test)]
#[path = "policy_catalog.test.rs"]
mod tests;
