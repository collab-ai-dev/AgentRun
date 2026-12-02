//! The node's network policy catalog: what the node knows of each tenant's policies, filled from
//! the cell and read by every start, take and egress worker.
//!
//! - A **tenant scope** is the tenant's catalog as the node synchronized it: the sync cursor, each
//!   version it names (its content digest, state and revision), the mandatory epoch (which never
//!   moves backwards), whether the tenant's authority is revoked, and its ceiling pin.
//! - **Content** is held by digest as a canonical policy, checked against the digest its version
//!   names. Every content object stays resident for the life of the process: a hit performs no
//!   I/O. A content object alone grants no authority; a version of the tenant's scope does.
//! - **Hints** are the cell's preparation hints (`network-policies:prepare`): at most
//!   [`MAX_QUEUED_TENANTS`] tenants wait, a newer hint of a tenant replaces its older one, and a
//!   hint whose synchronization failed is queued again unless a newer one came.
//! - The **sync gate** lets [`MAX_SYNCS`] tenants synchronize at once, one sync per tenant.
//! - Scopes and contents are kept under the catalog's directory (`scopes/<tenant>.json`,
//!   `contents/<digest>`), each written whole by a rename, by the maintenance pass; a start loads
//!   them back, checking each content against the digest that names it.
//!
//! The transport is the caller's: [`PolicyCatalog::sync_request`] builds the call of one tenant,
//! [`PolicyCatalog::apply_sync`] takes its answer, [`PolicyCatalog::missing_contents`] names the
//! contents to read and [`PolicyCatalog::insert_document`] takes each.

use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_network_policy::{CanonicalPolicy, PolicyDigest};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::{Location, Snafu};

/// The most tenants whose hints wait at once.
pub const MAX_QUEUED_TENANTS: usize = 1_024;

/// The most references one hint or one sync names.
pub const MAX_REQUIRED: usize = 16;

/// The most tenants that synchronize at once.
pub const MAX_SYNCS: usize = 8;

/// The changes one sync call asks for.
pub const SYNC_LIMIT: u64 = 128;

/// The hints one maintenance pass takes.
pub const HINTS_PER_PASS: usize = 4;

/// The tenants one maintenance pass visits.
pub const TENANTS_PER_PASS: usize = 4;

/// The contents one visit of a tenant reads.
pub const CONTENTS_PER_VISIT: usize = 16;

/// The objects of each kind one maintenance pass persists.
pub const PERSIST_PER_PASS: usize = 16;

/// The bound of one tenant's synchronization.
pub const SYNC_DEADLINE: Duration = Duration::from_secs(5);

/// The period of the maintenance pass.
pub const PASS_PERIOD: Duration = Duration::from_secs(1);

/// An error of the policy catalog.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PolicyError {
    #[snafu(display("{what}"))]
    Unavailable {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a policy answer of the cell: {what}"))]
    Invalid {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {}", path.display()))]
    Io {
        what: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl PolicyError {
    fn unavailable(what: impl Into<String>) -> Self {
        UnavailableSnafu { what: what.into() }.build()
    }

    fn invalid(what: impl Into<String>) -> Self {
        InvalidSnafu { what: what.into() }.build()
    }

    fn io(what: &'static str, path: &Path) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.to_path_buf();
        move |error| PolicyError::Io {
            what,
            path,
            error,
            location: snafu::location!(),
        }
    }
}

impl ErrorExt for PolicyError {
    fn status_code(&self) -> StatusCode {
        match self {
            PolicyError::Unavailable { .. } | PolicyError::Invalid { .. } => {
                StatusCode::Internal(InternalCode::NetworkUnavailable)
            }
            PolicyError::Io { .. } => StatusCode::Internal(InternalCode::StoreFailed),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The catalog's result.
pub type Result<T, E = PolicyError> = std::result::Result<T, E>;

/// A version of a tenant's policy as the node knows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyVersionView {
    /// The policy.
    pub policy_id: String,
    /// The version.
    pub version: String,
    /// Its content digest.
    pub content_digest: String,
    /// Its state.
    pub state: internal::NetworkPolicyVersionState,
    /// The catalog revision of its last change.
    pub revision: u64,
}

impl PolicyVersionView {
    /// Whether a new selection may name the version.
    pub fn is_selectable(&self) -> bool {
        self.state == internal::NetworkPolicyVersionState::Active
    }

    /// Whether a running binding that pins it may keep it.
    pub fn keeps_bindings(&self) -> bool {
        self.state != internal::NetworkPolicyVersionState::Revoked
    }
}

/// A tenant's scope as the node knows it, beside its versions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScopeView {
    /// The tenant's mandatory epoch; it never moves backwards.
    pub mandatory_epoch: u64,
    /// The tenant's authority is revoked: no binding of it stands.
    pub revoked: bool,
    /// The tenant's ceiling, where it has one.
    pub ceiling: Option<internal::NetworkPolicyPin>,
    /// The versions the node knows.
    pub versions: usize,
    /// Whether the scope's baseline ended: the node holds every version of the tenant up to the
    /// cursor.
    pub synchronized: bool,
}

/// A preparation hint taken from the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    /// The tenant.
    pub tenant: TenantId,
    /// The versions to prepare.
    pub required: Vec<internal::NetworkPolicyReference>,
    generation: u64,
}

/// A hint refused: the queue holds its most tenants and this one is not among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HintQueueFull;

/// A tenant's place in the sync gate; dropping it frees the place.
#[derive(Debug)]
pub struct SyncPlace {
    catalog: Arc<CatalogInner>,
    tenant: TenantId,
}

impl Drop for SyncPlace {
    fn drop(&mut self) {
        self.catalog.syncing.lock().remove(&self.tenant);
    }
}

/// What one applied sync answer leaves to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// More changes wait: the caller calls again at once.
    pub has_more: bool,
    /// The answer started a new baseline: what the node held of the scope was dropped.
    pub reset: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cursor: Option<internal::NetworkPolicyCursor>,
    /// Each version by `policy_id@version`.
    #[serde(default)]
    versions: BTreeMap<String, PolicyVersionView>,
    #[serde(default)]
    mandatory_epoch: u64,
    #[serde(default)]
    revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ceiling: Option<internal::NetworkPolicyPin>,
}

fn version_key(policy_id: &str, version: &str) -> String {
    format!("{policy_id}@{version}")
}

impl Scope {
    /// Takes a version at its revision: an older revision of a version held changes nothing.
    fn upsert(&mut self, view: PolicyVersionView) {
        let key = version_key(&view.policy_id, &view.version);
        match self.versions.get_mut(&key) {
            Some(held) => {
                if view.revision >= held.revision {
                    *held = view;
                }
            }
            None => {
                self.versions.insert(key, view);
            }
        }
    }
}

#[derive(Debug, Default)]
struct Hints {
    order: VecDeque<TenantId>,
    pending: AHashMap<TenantId, (Vec<internal::NetworkPolicyReference>, u64)>,
    generation: u64,
}

#[derive(Debug, Default)]
struct State {
    scopes: BTreeMap<TenantId, Scope>,
    dirty: VecDeque<TenantId>,
    visit: usize,
}

#[derive(Debug)]
struct CatalogInner {
    dir: Option<PathBuf>,
    state: Mutex<State>,
    contents: Mutex<AHashMap<PolicyDigest, Arc<CanonicalPolicy>>>,
    unpersisted: Mutex<VecDeque<PolicyDigest>>,
    hints: Mutex<Hints>,
    syncing: Mutex<AHashSet<TenantId>>,
}

/// The node's network policy catalog.
#[derive(Clone, Debug)]
pub struct PolicyCatalog {
    inner: Arc<CatalogInner>,
}

fn state_of(state: internal::NetworkPolicyVersionState) -> u8 {
    match state {
        internal::NetworkPolicyVersionState::Active => 0,
        internal::NetworkPolicyVersionState::Retired => 1,
        internal::NetworkPolicyVersionState::Revoked => 2,
    }
}

fn digest_of(text: &str) -> Result<PolicyDigest> {
    PolicyDigest::parse(text)
        .map_err(|error| PolicyError::invalid(format!("a content digest {text}: {error}")))
}

fn view_of(metadata: &internal::NetworkPolicyMetadata) -> PolicyVersionView {
    PolicyVersionView {
        policy_id: metadata.reference.policy_id.clone(),
        version: metadata.reference.version.clone(),
        content_digest: metadata.content_digest.clone(),
        state: metadata.state,
        revision: metadata.revision,
    }
}

/// The canonical policy of a document the cell sent.
pub fn canonical(document: &internal::NetworkPolicyDocument) -> Result<CanonicalPolicy> {
    let bytes = serde_json::to_vec(document)
        .map_err(|error| PolicyError::invalid(format!("a policy document: {error}")))?;
    CanonicalPolicy::from_json(&bytes)
        .map_err(|error| PolicyError::invalid(format!("a policy document: {error}")))
}

/// The canonical policy of a document the cell sent, checked against the digest its version
/// names.
pub fn canonical_of(
    document: &internal::NetworkPolicyDocument,
    expected: &str,
) -> Result<CanonicalPolicy> {
    let expected = digest_of(expected)?;
    let policy = canonical(document)?;
    if *policy.digest() != expected {
        return Err(PolicyError::invalid(format!(
            "a document of digest {} sent as {expected}",
            policy.digest()
        )));
    }
    Ok(policy)
}

impl PolicyCatalog {
    /// An empty catalog that keeps nothing on disk.
    pub fn in_memory() -> Self {
        PolicyCatalog::with_dir(None)
    }

    fn with_dir(dir: Option<PathBuf>) -> Self {
        PolicyCatalog {
            inner: Arc::new(CatalogInner {
                dir,
                state: Mutex::new(State::default()),
                contents: Mutex::new(AHashMap::new()),
                unpersisted: Mutex::new(VecDeque::new()),
                hints: Mutex::new(Hints::default()),
                syncing: Mutex::new(AHashSet::new()),
            }),
        }
    }

    /// The catalog kept under `dir`, with every scope and content kept there loaded back: a
    /// content that does not match its digest, or a scope that does not read, is left in place
    /// and counted; it is fetched again from its source on first use.
    pub fn open(dir: &Path) -> Result<(Self, usize)> {
        let catalog = PolicyCatalog::with_dir(Some(dir.to_path_buf()));
        let mut skipped = 0;
        for sub in ["scopes", "contents"] {
            let path = dir.join(sub);
            std::fs::create_dir_all(&path).map_err(PolicyError::io("create", &path))?;
        }
        let contents = dir.join("contents");
        let entries = std::fs::read_dir(&contents).map_err(PolicyError::io("read", &contents))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let loaded = PolicyDigest::parse(&format!("sha256:{name}"))
                .ok()
                .and_then(|digest| {
                    let bytes = std::fs::read(entry.path()).ok()?;
                    CanonicalPolicy::from_canonical_bytes_checked(&bytes, &digest).ok()
                });
            match loaded {
                Some(policy) => {
                    catalog
                        .inner
                        .contents
                        .lock()
                        .insert(*policy.digest(), Arc::new(policy));
                }
                None => skipped += 1,
            }
        }
        let scopes = dir.join("scopes");
        let entries = std::fs::read_dir(&scopes).map_err(PolicyError::io("read", &scopes))?;
        let mut state = catalog.inner.state.lock();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(tenant) = name.strip_suffix(".json") else {
                continue;
            };
            let loaded = TenantId::parse(tenant).ok().and_then(|tenant| {
                let bytes = std::fs::read(entry.path()).ok()?;
                let scope: Scope = serde_json::from_slice(&bytes).ok()?;
                Some((tenant, scope))
            });
            match loaded {
                Some((tenant, scope)) => {
                    state.scopes.insert(tenant, scope);
                }
                None => skipped += 1,
            }
        }
        drop(state);
        Ok((catalog, skipped))
    }

    // ---------------------------------------------------------------- reads

    /// The content of a digest, where the node holds it.
    pub fn content(&self, digest: &PolicyDigest) -> Option<Arc<CanonicalPolicy>> {
        self.inner.contents.lock().get(digest).cloned()
    }

    /// The content of a digest's text, where it parses and the node holds it.
    pub fn content_of(&self, digest: &str) -> Option<Arc<CanonicalPolicy>> {
        PolicyDigest::parse(digest)
            .ok()
            .and_then(|digest| self.content(&digest))
    }

    /// The contents held.
    pub fn content_count(&self) -> usize {
        self.inner.contents.lock().len()
    }

    /// A version of a tenant's policy, where the node knows it.
    pub fn version(
        &self,
        tenant: &TenantId,
        policy_id: &str,
        version: &str,
    ) -> Option<PolicyVersionView> {
        let state = self.inner.state.lock();
        state
            .scopes
            .get(tenant)?
            .versions
            .get(&version_key(policy_id, version))
            .cloned()
    }

    /// The content a tenant's version pins, where the node knows the version, may still bind it
    /// and holds its content: the read of a start, a take or an egress worker.
    pub fn pinned(
        &self,
        tenant: &TenantId,
        reference: &internal::NetworkPolicyReference,
    ) -> Option<Arc<CanonicalPolicy>> {
        let view = self.version(tenant, &reference.policy_id, &reference.version)?;
        if !view.keeps_bindings() || self.scope(tenant).is_some_and(|scope| scope.revoked) {
            return None;
        }
        self.content_of(&view.content_digest)
    }

    /// A tenant's scope, where the node synchronized it.
    pub fn scope(&self, tenant: &TenantId) -> Option<ScopeView> {
        let state = self.inner.state.lock();
        let scope = state.scopes.get(tenant)?;
        Some(ScopeView {
            mandatory_epoch: scope.mandatory_epoch,
            revoked: scope.revoked,
            ceiling: scope.ceiling.clone(),
            versions: scope.versions.len(),
            synchronized: scope
                .cursor
                .as_ref()
                .is_some_and(|cursor| cursor.mode == internal::NetworkPolicySyncMode::Changes),
        })
    }

    /// The tenants the node synchronized.
    pub fn tenants(&self) -> Vec<TenantId> {
        self.inner.state.lock().scopes.keys().copied().collect()
    }

    // ---------------------------------------------------------------- hints

    /// Queues a preparation hint: a newer hint of a tenant replaces its older one; a tenant not
    /// queued is refused while [`MAX_QUEUED_TENANTS`] wait.
    pub fn hint(
        &self,
        tenant: TenantId,
        required: Vec<internal::NetworkPolicyReference>,
    ) -> std::result::Result<(), HintQueueFull> {
        let mut hints = self.inner.hints.lock();
        hints.generation += 1;
        let generation = hints.generation;
        if let Some(pending) = hints.pending.get_mut(&tenant) {
            *pending = (required, generation);
            return Ok(());
        }
        if hints.pending.len() >= MAX_QUEUED_TENANTS {
            return Err(HintQueueFull);
        }
        hints.pending.insert(tenant, (required, generation));
        hints.order.push_back(tenant);
        Ok(())
    }

    /// Takes up to `most` hints, oldest first.
    pub fn take_hints(&self, most: usize) -> Vec<Hint> {
        let mut hints = self.inner.hints.lock();
        let mut taken = Vec::new();
        while taken.len() < most {
            let Some(tenant) = hints.order.pop_front() else {
                break;
            };
            if let Some((required, generation)) = hints.pending.remove(&tenant) {
                taken.push(Hint {
                    tenant,
                    required,
                    generation,
                });
            }
        }
        taken
    }

    /// Queues a hint again after its synchronization failed, unless a newer hint of the tenant
    /// came meanwhile or the queue is full.
    pub fn requeue(&self, hint: Hint) {
        let mut hints = self.inner.hints.lock();
        if hints.pending.contains_key(&hint.tenant) || hints.pending.len() >= MAX_QUEUED_TENANTS {
            return;
        }
        hints
            .pending
            .insert(hint.tenant, (hint.required, hint.generation));
        hints.order.push_back(hint.tenant);
    }

    /// The hints waiting.
    pub fn queued_hints(&self) -> usize {
        self.inner.hints.lock().pending.len()
    }

    // ---------------------------------------------------------------- the sync

    /// A place in the sync gate for `tenant`: none while the tenant synchronizes or
    /// [`MAX_SYNCS`] tenants do.
    pub fn begin_sync(&self, tenant: TenantId) -> Option<SyncPlace> {
        let mut syncing = self.inner.syncing.lock();
        if syncing.len() >= MAX_SYNCS || !syncing.insert(tenant) {
            return None;
        }
        Some(SyncPlace {
            catalog: Arc::clone(&self.inner),
            tenant,
        })
    }

    /// The next `most` tenants the maintenance pass visits, round-robin.
    pub fn next_visits(&self, most: usize) -> Vec<TenantId> {
        let mut state = self.inner.state.lock();
        let tenants: Vec<TenantId> = state.scopes.keys().copied().collect();
        if tenants.is_empty() {
            return Vec::new();
        }
        let start = state.visit % tenants.len();
        let picked: Vec<TenantId> = tenants
            .iter()
            .cycle()
            .skip(start)
            .take(most.min(tenants.len()))
            .copied()
            .collect();
        state.visit = start + picked.len();
        picked
    }

    /// The call that synchronizes `tenant` from where the node stands, asking for `required`.
    pub fn sync_request(
        &self,
        tenant: &TenantId,
        required: &[internal::NetworkPolicyReference],
    ) -> internal::NetworkPolicySyncRequest {
        let cursor = self
            .inner
            .state
            .lock()
            .scopes
            .get(tenant)
            .and_then(|scope| scope.cursor.clone());
        internal::NetworkPolicySyncRequest {
            tenant_id: tenant.to_string(),
            cursor,
            limit: SYNC_LIMIT,
            required: required.iter().take(MAX_REQUIRED).cloned().collect(),
        }
    }

    /// Applies a sync answer for `tenant`: a reset drops the versions held, each change and each
    /// required version is taken at its revision, the cursor moves, the mandatory epoch never
    /// moves backwards, and each required version's document becomes content once it matches
    /// its digest (a document that does not is refused and its version kept without content).
    pub fn apply_sync(
        &self,
        tenant: &TenantId,
        answer: &internal::NodeNetworkPolicySyncResponse,
    ) -> Result<Applied> {
        let catalog = &answer.catalog;
        if catalog.cursor.tenant_id != tenant.as_str() {
            return Err(PolicyError::invalid(format!(
                "the cursor names tenant {}, not {tenant}",
                catalog.cursor.tenant_id
            )));
        }
        for metadata in catalog
            .changes
            .iter()
            .chain(catalog.required.iter().map(|record| &record.metadata))
        {
            if metadata.tenant_id != tenant.as_str() {
                return Err(PolicyError::invalid(format!(
                    "a version of tenant {} in the answer of {tenant}",
                    metadata.tenant_id
                )));
            }
            digest_of(&metadata.content_digest)?;
        }
        let mut documents = Vec::new();
        for record in &catalog.required {
            match canonical_of(&record.document, &record.metadata.content_digest) {
                Ok(policy) => documents.push(policy),
                Err(error) => tracing::warn!(%tenant, %error, "a required policy document refused"),
            }
        }
        {
            let mut state = self.inner.state.lock();
            let scope = state.scopes.entry(*tenant).or_default();
            if catalog.reset {
                scope.versions.clear();
            }
            for metadata in &catalog.changes {
                scope.upsert(view_of(metadata));
            }
            for record in &catalog.required {
                scope.upsert(view_of(&record.metadata));
            }
            scope.cursor = Some(catalog.cursor.clone());
            scope.mandatory_epoch = scope.mandatory_epoch.max(answer.mandatory_epoch);
            scope.revoked = answer.revoked;
            scope.ceiling.clone_from(&answer.ceiling);
            if !state.dirty.contains(tenant) {
                state.dirty.push_back(*tenant);
            }
        }
        for policy in documents {
            self.insert(policy);
        }
        Ok(Applied {
            has_more: catalog.has_more,
            reset: catalog.reset,
        })
    }

    /// The digests of `tenant`'s versions a binding may pin, and its ceiling's, whose content the
    /// node does not hold: at most `most`.
    pub fn missing_contents(&self, tenant: &TenantId, most: usize) -> Vec<String> {
        let wanted: Vec<String> = {
            let state = self.inner.state.lock();
            let Some(scope) = state.scopes.get(tenant) else {
                return Vec::new();
            };
            let mut ordered: Vec<&PolicyVersionView> = scope
                .versions
                .values()
                .filter(|view| view.keeps_bindings())
                .collect();
            // Active versions first: a new selection names only those.
            ordered.sort_by_key(|view| (state_of(view.state), std::cmp::Reverse(view.revision)));
            scope
                .ceiling
                .iter()
                .map(|pin| pin.content_digest.clone())
                .chain(ordered.into_iter().map(|view| view.content_digest.clone()))
                .collect()
        };
        let contents = self.inner.contents.lock();
        let mut missing: Vec<String> = Vec::new();
        for digest in wanted {
            if missing.len() >= most {
                break;
            }
            let held =
                PolicyDigest::parse(&digest).is_ok_and(|parsed| contents.contains_key(&parsed));
            if !held && !missing.contains(&digest) {
                missing.push(digest);
            }
        }
        missing
    }

    /// Takes a document the cell sent for `digest`, once it matches the digest.
    pub fn insert_document(
        &self,
        digest: &str,
        document: &internal::NetworkPolicyDocument,
    ) -> Result<Arc<CanonicalPolicy>> {
        let policy = canonical_of(document, digest)?;
        Ok(self.insert(policy))
    }

    /// Holds a content object: resident for the life of the process.
    pub fn insert(&self, policy: CanonicalPolicy) -> Arc<CanonicalPolicy> {
        let digest = *policy.digest();
        let mut contents = self.inner.contents.lock();
        if let Some(held) = contents.get(&digest) {
            return Arc::clone(held);
        }
        let policy = Arc::new(policy);
        contents.insert(digest, Arc::clone(&policy));
        drop(contents);
        if self.inner.dir.is_some() {
            self.inner.unpersisted.lock().push_back(digest);
        }
        policy
    }

    /// Checks that a tenant's `required` versions resolve to content the node holds and may
    /// bind: refused as `network_unavailable` naming the first that does not.
    pub fn resolve(
        &self,
        tenant: &TenantId,
        required: &[internal::NetworkPolicyReference],
    ) -> Result<Vec<Arc<CanonicalPolicy>>> {
        if self.scope(tenant).is_some_and(|scope| scope.revoked) {
            return Err(PolicyError::unavailable(format!(
                "the network authority of tenant {tenant} is revoked"
            )));
        }
        required
            .iter()
            .map(|reference| {
                self.pinned(tenant, reference).ok_or_else(|| {
                    PolicyError::unavailable(format!(
                        "policy {}@{} of tenant {tenant} is not prepared here",
                        reference.policy_id, reference.version
                    ))
                })
            })
            .collect()
    }

    // ---------------------------------------------------------------- persistence

    /// Writes up to `most` contents and up to `most` scopes not yet kept, each whole by a rename;
    /// one that fails is queued again. Answers what was written.
    pub fn persist(&self, most: usize) -> usize {
        let Some(dir) = self.inner.dir.as_deref() else {
            return 0;
        };
        let mut written = 0;
        let digests: Vec<PolicyDigest> = {
            let mut pending = self.inner.unpersisted.lock();
            let take = most.min(pending.len());
            pending.drain(..take).collect()
        };
        for digest in digests {
            let Some(policy) = self.content(&digest) else {
                continue;
            };
            let name = hex_of(digest.as_bytes());
            let path = dir.join("contents").join(&name);
            match write_whole(&path, policy.canonical_bytes().as_bytes()) {
                Ok(()) => written += 1,
                Err(error) => {
                    tracing::warn!(%error, "a policy content was not kept");
                    self.inner.unpersisted.lock().push_back(digest);
                }
            }
        }
        let scopes: Vec<(TenantId, Scope)> = {
            let mut state = self.inner.state.lock();
            let take = most.min(state.dirty.len());
            let tenants: Vec<TenantId> = state.dirty.drain(..take).collect();
            tenants
                .into_iter()
                .filter_map(|tenant| Some((tenant, state.scopes.get(&tenant)?.clone())))
                .collect()
        };
        for (tenant, scope) in scopes {
            let path = dir.join("scopes").join(format!("{tenant}.json"));
            let written_scope = serde_json::to_vec(&scope)
                .map_err(|error| error.to_string())
                .and_then(|bytes| write_whole(&path, &bytes).map_err(|error| error.to_string()));
            match written_scope {
                Ok(()) => written += 1,
                Err(error) => {
                    tracing::warn!(%tenant, %error, "a policy scope was not kept");
                    let mut state = self.inner.state.lock();
                    if !state.dirty.contains(&tenant) {
                        state.dirty.push_back(tenant);
                    }
                }
            }
        }
        written
    }

    /// Whether every content and scope is kept.
    pub fn is_persisted(&self) -> bool {
        self.inner.unpersisted.lock().is_empty() && self.inner.state.lock().dirty.is_empty()
    }
}

fn hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// Writes `bytes` to `path` whole: to a pending file beside it, then renamed into place.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let staged = path.with_file_name(format!(".{name}.pending"));
    std::fs::write(&staged, bytes).map_err(PolicyError::io("write", &staged))?;
    std::fs::rename(&staged, path).map_err(PolicyError::io("place", path))
}

#[cfg(test)]
#[path = "policies.test.rs"]
mod tests;
