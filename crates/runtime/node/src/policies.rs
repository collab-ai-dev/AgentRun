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
//! - **Bindings** name what a run's egress is judged by: a start resolves its network's pins (its
//!   restrictions, its grants, the tenant's ceiling) and inline content into a composition, and
//!   the binding is named by its effective digest (the composition, the inspection profile, the
//!   node's deny set and the DNS servers). The egress workers and the policy table resolve an
//!   admission's digest to its binding here; a binding is kept (`bindings/<digest>.json`) so a
//!   restart restates the admissions of the runs that survive it.
//!
//! The transport is the caller's: [`PolicyCatalog::sync_request`] builds the call of one tenant,
//! [`PolicyCatalog::apply_sync`] takes its answer, [`PolicyCatalog::missing_contents`] names the
//! contents to read and [`PolicyCatalog::insert_document`] takes each.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_net::DnsServers;
use agentrun_network_policy::{CanonicalPolicy, Composition, InspectionProfile, PolicyDigest};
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

/// The most starts that wait at once for a place in the sync gate.
pub const MAX_WAITERS: usize = 128;

/// The changes one sync call asks for.
pub const SYNC_LIMIT: u64 = 128;

/// The most retired and revoked versions a tenant's scope keeps that its catalog no longer names.
pub const MAX_TERMINAL: usize = 4_096;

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

    #[snafu(display("a network the node cannot bind: {what}"))]
    Unbindable {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a DNS server the node refuses: {what}"))]
    RefusedServer {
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

    fn unbindable(what: impl Into<String>) -> Self {
        UnbindableSnafu { what: what.into() }.build()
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
            PolicyError::Unbindable { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            PolicyError::RefusedServer { .. } => StatusCode::Internal(InternalCode::Unsupported),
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

/// Why a binding of a tenant no longer stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Revocation {
    /// The tenant's network authority is revoked, which may be given back.
    Tenant,
    /// A version the binding pins is revoked, for good: `policy_id@version`.
    Version(String),
}

impl std::fmt::Display for Revocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Revocation::Tenant => f.write_str("the tenant's network authority is revoked"),
            Revocation::Version(version) => {
                write!(f, "the network policy version {version} is revoked")
            }
        }
    }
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
        self.catalog.freed.notify_waiters();
    }
}

/// A start's place among the waiters of the sync gate; dropping it leaves the queue.
#[derive(Debug)]
struct Waiting<'a> {
    waiters: &'a std::sync::atomic::AtomicUsize,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.waiters
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// What one applied sync answer leaves to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// More changes wait: the caller calls again at once.
    pub has_more: bool,
    /// The answer started a new baseline.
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
    /// While a baseline is read: the versions held from before it that it has not named yet.
    /// They bind as they did until it ends.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    unnamed: BTreeSet<String>,
    #[serde(default)]
    mandatory_epoch: u64,
    #[serde(default)]
    revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ceiling: Option<internal::NetworkPolicyPin>,
    /// Versions the cell named revoked without their content, as one it was asked for: at most
    /// [`MAX_TERMINAL`].
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    gone: BTreeSet<String>,
}

fn version_key(policy_id: &str, version: &str) -> String {
    format!("{policy_id}@{version}")
}

impl Scope {
    /// Starts a baseline: the versions held stay until it ends. The catalog that begins again may
    /// be one of an older backup, which knows nothing of a revocation this node saw.
    fn restart(&mut self) {
        self.unnamed = self.versions.keys().cloned().collect();
    }

    /// Checks a version against the one held: its content never changes within a catalog's
    /// history. One held from another history may have been made again with other content.
    fn check(&self, view: &PolicyVersionView, reset: bool) -> Result<()> {
        let key = version_key(&view.policy_id, &view.version);
        match self.versions.get(&key) {
            Some(held) if reset || self.unnamed.contains(&key) => {
                if held.content_digest != view.content_digest {
                    tracing::warn!(version = %key, "a policy version of an earlier catalog has other content now");
                }
                Ok(())
            }
            Some(held) if held.content_digest != view.content_digest => Err(PolicyError::invalid(
                format!("the version {key} has another content than before"),
            )),
            _ => Ok(()),
        }
    }

    /// Takes a version. Its state only rises, active, retired, revoked, whatever its revision
    /// says, unless it is another content under the name. Whether it is revoked and was not
    /// known to be.
    fn upsert(&mut self, view: PolicyVersionView) -> bool {
        let key = version_key(&view.policy_id, &view.version);
        let earlier = self.unnamed.remove(&key);
        let revoked = !view.keeps_bindings();
        let Some(held) = self.versions.get_mut(&key) else {
            self.versions.insert(key, view);
            return revoked;
        };
        let news = revoked && held.keeps_bindings();
        if held.content_digest != view.content_digest {
            *held = view;
            return revoked;
        }
        if state_of(view.state) > state_of(held.state) {
            held.state = view.state;
        }
        if earlier || view.revision > held.revision {
            held.revision = view.revision;
        }
        news
    }

    /// Why a binding with these pins no longer stands.
    fn revocation(&self, binding: &internal::NetworkPolicyBinding) -> Option<Revocation> {
        if self.revoked {
            return Some(Revocation::Tenant);
        }
        pins_of(binding).find_map(|pin| {
            let key = version_key(&pin.reference.policy_id, &pin.reference.version);
            let known = self.versions.get(&key).is_some_and(|view| {
                !view.keeps_bindings() && view.content_digest == pin.content_digest
            });
            (known || self.gone.contains(&key)).then_some(Revocation::Version(key))
        })
    }

    /// Ends a baseline: an active version it did not name is gone. A retired or a revoked one is
    /// kept as the evidence of it, the [`MAX_TERMINAL`] latest of them. How many went that way.
    fn settle(&mut self) -> usize {
        let mut kept: Vec<(u64, String)> = Vec::new();
        for key in std::mem::take(&mut self.unnamed) {
            match self.versions.get(&key) {
                Some(view) if view.is_selectable() => {
                    self.versions.remove(&key);
                }
                Some(view) => kept.push((view.revision, key)),
                None => {}
            }
        }
        kept.sort_unstable();
        let spare = kept.len().saturating_sub(MAX_TERMINAL);
        for (_, key) in kept.drain(..spare) {
            self.versions.remove(&key);
        }
        spare
    }
}

/// Every version `binding` pins.
fn pins_of(
    binding: &internal::NetworkPolicyBinding,
) -> impl Iterator<Item = &internal::NetworkPolicyPin> {
    let grants = binding.grants.iter().flatten();
    (binding.restrictions.iter().chain(grants)).chain(binding.ceiling.iter())
}

/// The versions a sync answer names, each once and at its highest state, after a check of the
/// whole answer against the call it answers.
fn versions_of(
    tenant: &TenantId,
    request: &internal::NetworkPolicySyncRequest,
    answer: &internal::NetworkPolicySyncResponse,
) -> Result<Vec<PolicyVersionView>> {
    let cursor = &answer.cursor;
    if cursor.tenant_id != tenant.as_str() || request.tenant_id != tenant.as_str() {
        return Err(PolicyError::invalid(format!(
            "the cursor names tenant {}, not {tenant}",
            cursor.tenant_id
        )));
    }
    if answer.changes.len() > usize::try_from(request.limit).unwrap_or(usize::MAX) {
        return Err(PolicyError::invalid("more changes than were asked for"));
    }
    let baseline = cursor.mode == internal::NetworkPolicySyncMode::Baseline;
    if (answer.has_more && cursor.after >= cursor.watermark) || (baseline && !answer.has_more) {
        return Err(PolicyError::invalid(
            "the page's position does not agree with what is left",
        ));
    }
    if !answer.reset {
        let Some(from) = &request.cursor else {
            return Err(PolicyError::invalid("a first page that starts nothing"));
        };
        if from.epoch != cursor.epoch || cursor.after < from.after {
            return Err(PolicyError::invalid(
                "the page goes back behind the call it answers",
            ));
        }
    }
    let mut asked = BTreeSet::new();
    for record in &answer.required {
        let named = &record.metadata.reference;
        if !request.required.contains(named)
            || !asked.insert(version_key(&named.policy_id, &named.version))
        {
            return Err(PolicyError::invalid(format!(
                "the required version {}@{} was not asked for, or stands twice",
                named.policy_id, named.version
            )));
        }
    }
    let mut views: BTreeMap<String, PolicyVersionView> = BTreeMap::new();
    let required = answer.required.iter().map(|record| &record.metadata);
    for metadata in answer.changes.iter().chain(required) {
        if metadata.tenant_id != tenant.as_str() || metadata.catalog_epoch != cursor.epoch {
            return Err(PolicyError::invalid(format!(
                "a version of tenant {} or of another catalog in the answer of {tenant}",
                metadata.tenant_id
            )));
        }
        digest_of(&metadata.content_digest)?;
        let view = view_of(metadata);
        let key = version_key(&view.policy_id, &view.version);
        match views.get_mut(&key) {
            None => {
                views.insert(key, view);
            }
            Some(other) if *other == view => {}
            Some(other)
                if other.content_digest != view.content_digest
                    || other.revision == view.revision =>
            {
                return Err(PolicyError::invalid(format!(
                    "the answer contradicts itself about the version {key}"
                )));
            }
            Some(other) => {
                let highest = if state_of(view.state) > state_of(other.state) {
                    view.state
                } else {
                    other.state
                };
                other.revision = other.revision.max(view.revision);
                other.state = highest;
            }
        }
    }
    Ok(views.into_values().collect())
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
    /// The tenants whose authority shrank since [`PolicyCatalog::take_narrowed`] was asked.
    narrowed: BTreeSet<TenantId>,
}

/// A binding as it is kept: the digests of its components, its profile and its DNS servers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptBinding {
    restrictions: Vec<PolicyDigest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grants: Option<Vec<PolicyDigest>>,
    inspected: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dns: Vec<SocketAddr>,
}

/// What a binding's effective digest names: the composition a run's egress is judged by.
#[derive(Clone, Debug)]
pub struct BoundPolicy {
    /// The effective digest: the composition, the profile, the node's deny set and the DNS
    /// servers.
    pub effective: PolicyDigest,
    /// The components that intersect: the restrictions, the inline content and the tenant's
    /// ceiling.
    pub restrictions: Vec<Arc<CanonicalPolicy>>,
    /// The grants; none where the selection names no grant list.
    pub grants: Option<Vec<Arc<CanonicalPolicy>>>,
    /// Whether the profile inspects.
    pub inspected: bool,
    /// The network's DNS servers; none asks the node's resolver.
    pub dns: Vec<SocketAddr>,
}

#[derive(Debug)]
struct CatalogInner {
    dir: Option<PathBuf>,
    state: Mutex<State>,
    contents: Mutex<AHashMap<PolicyDigest, Arc<CanonicalPolicy>>>,
    unpersisted: Mutex<VecDeque<PolicyDigest>>,
    hints: Mutex<Hints>,
    syncing: Mutex<AHashSet<TenantId>>,
    /// Woken whenever a place in the sync gate frees.
    freed: tokio::sync::Notify,
    /// The starts that wait for a place in the sync gate.
    waiters: std::sync::atomic::AtomicUsize,
    bindings: Mutex<AHashMap<PolicyDigest, KeptBinding>>,
    unpersisted_bindings: Mutex<VecDeque<PolicyDigest>>,
    /// The digest of the node's deny set, which every effective digest names.
    deny_set: Mutex<[u8; 32]>,
    /// The node's check of a network's DNS servers; none checks only their form.
    server_check: Mutex<Option<ServerCheck>>,
}

/// The node's check of a network's DNS servers: against its deny set and the addresses it
/// holds. An error names the refused server and why.
#[derive(Clone)]
pub struct ServerCheck(pub Arc<ServerCheckFn>);

/// The function of a [`ServerCheck`].
pub type ServerCheckFn = dyn Fn(&[SocketAddr]) -> std::result::Result<(), String> + Send + Sync;

impl std::fmt::Debug for ServerCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ServerCheck")
    }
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
                freed: tokio::sync::Notify::new(),
                waiters: std::sync::atomic::AtomicUsize::new(0),
                bindings: Mutex::new(AHashMap::new()),
                unpersisted_bindings: Mutex::new(VecDeque::new()),
                deny_set: Mutex::new([0; 32]),
                server_check: Mutex::new(None),
            }),
        }
    }

    /// States the digest of the node's deny set, which every effective digest bound after it
    /// names: the node states it once, before it serves.
    pub fn set_deny_set(&self, digest: [u8; 32]) {
        *self.inner.deny_set.lock() = digest;
    }

    /// States the node's check of a network's DNS servers, which every binding after it runs
    /// before anything is kept.
    pub fn set_server_check(&self, check: ServerCheck) {
        *self.inner.server_check.lock() = Some(check);
    }

    /// A network's DNS servers, checked by the node's check where it states one.
    fn servers_of(&self, dns: Option<&internal::NetworkDns>) -> Result<Option<DnsServers>> {
        let servers = dns_servers(dns)?;
        let check = self.inner.server_check.lock().clone();
        if let (Some(servers), Some(check)) = (&servers, check) {
            (check.0)(servers.servers()).map_err(|what| RefusedServerSnafu { what }.build())?;
        }
        Ok(servers)
    }

    /// The catalog kept under `dir`, with every scope and content kept there loaded back: a
    /// content that does not match its digest, or a scope that does not read, is left in place
    /// and counted; it is fetched again from its source on first use.
    pub fn open(dir: &Path) -> Result<(Self, usize)> {
        let catalog = PolicyCatalog::with_dir(Some(dir.to_path_buf()));
        let mut skipped = 0;
        for sub in ["scopes", "contents", "bindings"] {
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
        let bindings = dir.join("bindings");
        let entries = std::fs::read_dir(&bindings).map_err(PolicyError::io("read", &bindings))?;
        let mut held = catalog.inner.bindings.lock();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(hex) = name.strip_suffix(".json") else {
                continue;
            };
            let loaded = PolicyDigest::parse(&format!("sha256:{hex}"))
                .ok()
                .and_then(|digest| {
                    let bytes = std::fs::read(entry.path()).ok()?;
                    let kept: KeptBinding = serde_json::from_slice(&bytes).ok()?;
                    Some((digest, kept))
                });
            match loaded {
                Some((digest, kept)) => {
                    held.insert(digest, kept);
                }
                None => skipped += 1,
            }
        }
        drop(held);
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

    /// A place in the sync gate for `tenant`, waited for until `deadline`: a start whose binding
    /// misses synchronizes its tenant within its own deadline. It waits while the tenant
    /// synchronizes already or the gate is full, among at most [`MAX_WAITERS`] waiters; one past
    /// that, and one whose deadline passes, is refused `network_unavailable`.
    pub async fn wait_sync(
        &self,
        tenant: TenantId,
        deadline: tokio::time::Instant,
    ) -> Result<SyncPlace> {
        if let Some(place) = self.begin_sync(tenant) {
            return Ok(place);
        }
        let waiters = &self.inner.waiters;
        if waiters.fetch_add(1, std::sync::atomic::Ordering::AcqRel) >= MAX_WAITERS {
            waiters.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            return Err(PolicyError::unavailable("waiter limit reached"));
        }
        let _waiting = Waiting { waiters };
        loop {
            let freed = self.inner.freed.notified();
            tokio::pin!(freed);
            // Registered before the check, so a place freed in between wakes this waiter.
            freed.as_mut().enable();
            if let Some(place) = self.begin_sync(tenant) {
                return Ok(place);
            }
            if tokio::time::timeout_at(deadline, freed).await.is_err() {
                return Err(PolicyError::unavailable(format!(
                    "the policy sync of tenant {tenant} found no place before the start's deadline"
                )));
            }
        }
    }

    /// The starts that wait for a place in the sync gate now.
    pub fn sync_waiters(&self) -> usize {
        self.inner
            .waiters
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Why a binding of `tenant` no longer stands: the tenant is revoked, or a version it pins
    /// is. None too where the node does not know one of them: only a revocation it was told of
    /// ends what stands.
    pub fn revocation(
        &self,
        tenant: &TenantId,
        binding: &internal::NetworkPolicyBinding,
    ) -> Option<Revocation> {
        let state = self.inner.state.lock();
        state.scopes.get(tenant)?.revocation(binding)
    }

    /// The tenants whose network authority shrank since the last call: one was revoked, or a
    /// version of it, or its mandatory epoch rose. What stands of them is to be judged again.
    pub fn take_narrowed(&self) -> BTreeSet<TenantId> {
        std::mem::take(&mut self.inner.state.lock().narrowed)
    }

    /// The references a binding pins that the tenant's scope does not hold for binding: what a
    /// start whose binding misses asks its sync for (at most [`MAX_REQUIRED`]).
    pub fn missing_pins(
        &self,
        tenant: &TenantId,
        binding: &internal::NetworkPolicyBinding,
    ) -> Vec<internal::NetworkPolicyReference> {
        pins_of(binding)
            .filter(|pin| self.pin(tenant, pin).is_err())
            .map(|pin| pin.reference.clone())
            .take(MAX_REQUIRED)
            .collect()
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

    /// Applies the answer of `request`, a call of [`PolicyCatalog::sync_request`] for `tenant`. It
    /// is checked as a whole before anything is written, and one that is refused leaves the scope
    /// as it was. The state of a version only rises, and no baseline undoes one; an active version
    /// that a baseline does not name goes when the baseline ends. The mandatory epoch never moves
    /// backwards. The cursor moves only from where `request` stood: an answer that comes late
    /// adds states, and nothing else. Each required version's document becomes content once it
    /// matches its digest (a document that does not is refused and its version kept without
    /// content).
    pub fn apply_sync(
        &self,
        tenant: &TenantId,
        request: &internal::NetworkPolicySyncRequest,
        answer: &internal::NodeNetworkPolicySyncResponse,
    ) -> Result<Applied> {
        let catalog = &answer.catalog;
        let views = versions_of(tenant, request, catalog)?;
        let mut documents = Vec::new();
        for record in &catalog.required {
            match canonical_of(&record.document, &record.metadata.content_digest) {
                Ok(policy) => documents.push(policy),
                Err(error) => tracing::warn!(%tenant, %error, "a required policy document refused"),
            }
        }
        for none in &catalog.missing {
            let (policy, version) = (&none.reference.policy_id, &none.reference.version);
            tracing::warn!(%tenant, %policy, %version, why = %none.reason, "the cell has no such policy version for the start that needs it");
        }
        {
            let mut state = self.inner.state.lock();
            let known = state.scopes.get(tenant);
            let held = known.and_then(|scope| scope.cursor.as_ref());
            let current = held == request.cursor.as_ref();
            if !current && held.is_none_or(|held| held.epoch != catalog.cursor.epoch) {
                return Err(PolicyError::invalid(
                    "a late page of a catalog that began again",
                ));
            }
            if let Some(known) = known {
                for view in &views {
                    known.check(view, current && catalog.reset)?;
                }
            }
            let scope = state.scopes.entry(*tenant).or_default();
            if current && catalog.reset {
                scope.restart();
            }
            let mut narrowed = answer.revoked && !scope.revoked;
            for view in views {
                narrowed |= scope.upsert(view);
            }
            for none in &catalog.missing {
                if none.reason == internal::NetworkPolicyMissingReason::Revoked
                    && scope.gone.len() < MAX_TERMINAL
                {
                    let named = &none.reference;
                    narrowed |= (scope.gone).insert(version_key(&named.policy_id, &named.version));
                }
            }
            narrowed |= answer.mandatory_epoch > scope.mandatory_epoch;
            scope.mandatory_epoch = scope.mandatory_epoch.max(answer.mandatory_epoch);
            if current {
                scope.cursor = Some(catalog.cursor.clone());
                scope.revoked = answer.revoked;
                scope.ceiling.clone_from(&answer.ceiling);
                if catalog.cursor.mode == internal::NetworkPolicySyncMode::Changes {
                    let dropped = scope.settle();
                    if dropped > 0 {
                        tracing::warn!(%tenant, dropped, "ended policy versions of an earlier catalog are forgotten");
                    }
                }
            } else {
                scope.revoked |= answer.revoked;
            }
            if narrowed {
                state.narrowed.insert(*tenant);
            }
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

    // ---------------------------------------------------------------- bindings

    /// The content a pin names, where the tenant's version still binds and its content is the
    /// pinned one.
    fn pin(
        &self,
        tenant: &TenantId,
        pin: &internal::NetworkPolicyPin,
    ) -> Result<Arc<CanonicalPolicy>> {
        let policy = self.pinned(tenant, &pin.reference).ok_or_else(|| {
            PolicyError::unavailable(format!(
                "policy {}@{} of tenant {tenant} is not prepared here",
                pin.reference.policy_id, pin.reference.version
            ))
        })?;
        if policy.digest().to_string() != pin.content_digest {
            return Err(PolicyError::unavailable(format!(
                "policy {}@{} of tenant {tenant} pins content {} the node does not hold",
                pin.reference.policy_id, pin.reference.version, pin.content_digest
            )));
        }
        Ok(policy)
    }

    /// Binds a managed start's network: its pins resolved to content the tenant's scope still
    /// binds (refused as `network_unavailable` naming the first that does not) at the tenant's
    /// epoch or a later one (an older one is refused the same way), its inline
    /// content checked against the digest the binding names, the composition checked against
    /// the profile, and the binding kept under its effective digest.
    pub fn bind(
        &self,
        tenant: &TenantId,
        binding: &internal::NetworkPolicyBinding,
        inline: Option<&internal::NetworkPolicyDocument>,
        profile: internal::NetworkInspectionProfile,
        dns: Option<&internal::NetworkDns>,
    ) -> Result<BoundPolicy> {
        let profile = inspection(profile);
        let dns = self.servers_of(dns)?;
        let dns = dns.as_ref();
        if let Some(scope) = self.scope(tenant) {
            if scope.revoked {
                return Err(PolicyError::unavailable(format!(
                    "the network authority of tenant {tenant} is revoked"
                )));
            }
            // A tenant's ceiling changes only with its epoch, so an older epoch is an older
            // ceiling. The cell reads the tenant's again when it asks again.
            if binding.mandatory_epoch < scope.mandatory_epoch {
                return Err(PolicyError::unavailable(format!(
                    "the network names epoch {} of tenant {tenant}, which is at {}",
                    binding.mandatory_epoch, scope.mandatory_epoch
                )));
            }
        }
        let mut restrictions = binding
            .restrictions
            .iter()
            .map(|pin| self.pin(tenant, pin))
            .collect::<Result<Vec<_>>>()?;
        let grants = binding
            .grants
            .as_ref()
            .map(|grants| {
                grants
                    .iter()
                    .map(|pin| self.pin(tenant, pin))
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?;
        let ceiling = binding
            .ceiling
            .as_ref()
            .map(|pin| self.pin(tenant, pin))
            .transpose()?;
        let unbindable = |error: PolicyError| PolicyError::unbindable(error.to_string());
        let inline = match (inline, binding.inline_digest.as_deref()) {
            (Some(document), Some(digest)) => {
                Some(self.insert(canonical_of(document, digest).map_err(unbindable)?))
            }
            (Some(document), None) => Some(self.insert(canonical(document).map_err(unbindable)?)),
            (None, Some(digest)) => Some(self.content_of(digest).ok_or_else(|| {
                PolicyError::unavailable(format!(
                    "the inline policy {digest} the binding names is not held here"
                ))
            })?),
            (None, None) => None,
        };
        let composition = Composition::new(restrictions.clone(), grants.clone(), inline, ceiling)
            .map_err(|error| PolicyError::unbindable(error.to_string()))?;
        composition
            .check_profile(profile)
            .map_err(|error| PolicyError::unbindable(error.to_string()))?;
        restrictions.extend(composition.inline().cloned());
        restrictions.extend(composition.ceiling().cloned());
        Ok(self.keep(restrictions, grants, profile, dns))
    }

    /// Binds a standalone start's network: its inline content alone (a standalone node holds no
    /// tenant catalog, so a selection naming references is the caller's to refuse), or nothing,
    /// which allows everything the node's deny set does not deny.
    pub fn bind_inline(
        &self,
        inline: Option<&internal::NetworkPolicyDocument>,
        profile: internal::NetworkInspectionProfile,
        dns: Option<&internal::NetworkDns>,
    ) -> Result<BoundPolicy> {
        let profile = inspection(profile);
        let dns = self.servers_of(dns)?;
        let dns = dns.as_ref();
        let inline = inline
            .map(|document| {
                canonical(document)
                    .map(|policy| self.insert(policy))
                    .map_err(|error| PolicyError::unbindable(error.to_string()))
            })
            .transpose()?;
        let composition = Composition::new(Vec::new(), None, inline.clone(), None)
            .map_err(|error| PolicyError::unbindable(error.to_string()))?;
        composition
            .check_profile(profile)
            .map_err(|error| PolicyError::unbindable(error.to_string()))?;
        Ok(self.keep(inline.into_iter().collect(), None, profile, dns))
    }

    /// Names a composition by its effective digest and keeps it.
    fn keep(
        &self,
        restrictions: Vec<Arc<CanonicalPolicy>>,
        grants: Option<Vec<Arc<CanonicalPolicy>>>,
        profile: InspectionProfile,
        dns: Option<&DnsServers>,
    ) -> BoundPolicy {
        let restriction_digests: Vec<PolicyDigest> =
            restrictions.iter().map(|policy| *policy.digest()).collect();
        let grant_digests: Option<Vec<PolicyDigest>> = grants
            .as_ref()
            .map(|grants| grants.iter().map(|policy| *policy.digest()).collect());
        let composition =
            agentrun_net::composition_digest(&restriction_digests, grant_digests.as_deref());
        let deny_set = *self.inner.deny_set.lock();
        let effective = agentrun_net::effective_digest(&composition, profile, &deny_set, dns);
        let servers: Vec<SocketAddr> = dns.map(|dns| dns.servers().to_vec()).unwrap_or_default();
        let kept = KeptBinding {
            restrictions: restriction_digests,
            grants: grant_digests,
            inspected: profile.inspects(),
            dns: servers.clone(),
        };
        let fresh = self.inner.bindings.lock().insert(effective, kept).is_none();
        if fresh && self.inner.dir.is_some() {
            self.inner.unpersisted_bindings.lock().push_back(effective);
        }
        BoundPolicy {
            effective,
            restrictions,
            grants,
            inspected: profile.inspects(),
            dns: servers,
        }
    }

    /// The binding an admission's effective digest names, where the node bound it and holds
    /// every content it names.
    pub fn binding(&self, effective: &str) -> Option<BoundPolicy> {
        let digest = PolicyDigest::parse(effective).ok()?;
        let kept = self.inner.bindings.lock().get(&digest).cloned()?;
        let contents = |digests: &[PolicyDigest]| -> Option<Vec<Arc<CanonicalPolicy>>> {
            digests.iter().map(|digest| self.content(digest)).collect()
        };
        Some(BoundPolicy {
            effective: digest,
            restrictions: contents(&kept.restrictions)?,
            grants: match &kept.grants {
                Some(grants) => Some(contents(grants)?),
                None => None,
            },
            inspected: kept.inspected,
            dns: kept.dns,
        })
    }

    /// Checks a live update from the binding `current` (an effective digest) to `next`: a live
    /// update keeps the DNS servers, so one that changes them is refused as invalid, and one
    /// from a binding the node does not hold is refused as `network_unavailable` (it cannot
    /// tell the servers are kept).
    pub fn check_update(&self, current: &str, next: &BoundPolicy) -> Result<()> {
        let digest = PolicyDigest::parse(current)
            .map_err(|error| PolicyError::unavailable(format!("the binding {current}: {error}")))?;
        let Some(kept) = self.inner.bindings.lock().get(&digest).cloned() else {
            return Err(PolicyError::unavailable(format!(
                "the binding {current} the run is admitted under is not held here"
            )));
        };
        if kept.dns != next.dns {
            return Err(PolicyError::unbindable(
                "a live update keeps the DNS servers: this one changes them",
            ));
        }
        Ok(())
    }

    /// The bindings held.
    pub fn binding_count(&self) -> usize {
        self.inner.bindings.lock().len()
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
        let bindings: Vec<(PolicyDigest, KeptBinding)> = {
            let mut pending = self.inner.unpersisted_bindings.lock();
            let take = most.min(pending.len());
            let digests: Vec<PolicyDigest> = pending.drain(..take).collect();
            let held = self.inner.bindings.lock();
            digests
                .into_iter()
                .filter_map(|digest| Some((digest, held.get(&digest)?.clone())))
                .collect()
        };
        for (digest, kept) in bindings {
            let path = dir
                .join("bindings")
                .join(format!("{}.json", hex_of(digest.as_bytes())));
            let kept_binding = serde_json::to_vec(&kept)
                .map_err(|error| error.to_string())
                .and_then(|bytes| write_whole(&path, &bytes).map_err(|error| error.to_string()));
            match kept_binding {
                Ok(()) => written += 1,
                Err(error) => {
                    tracing::warn!(%error, "a policy binding was not kept");
                    self.inner.unpersisted_bindings.lock().push_back(digest);
                }
            }
        }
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
        self.inner.unpersisted.lock().is_empty()
            && self.inner.unpersisted_bindings.lock().is_empty()
            && self.inner.state.lock().dirty.is_empty()
    }
}

/// The profile of a network's inspection.
fn inspection(profile: internal::NetworkInspectionProfile) -> InspectionProfile {
    match profile {
        internal::NetworkInspectionProfile::Packet => InspectionProfile::Packet,
        internal::NetworkInspectionProfile::HttpTlsSni => InspectionProfile::HttpTlsSni,
    }
}

/// The port a DNS server that names none is asked on.
const DNS_PORT: u16 = 53;

/// A network's DNS servers: one to three, each an address and a port (53 where it names none);
/// none where the network names no server.
fn dns_servers(dns: Option<&internal::NetworkDns>) -> Result<Option<DnsServers>> {
    let Some(dns) = dns.filter(|dns| !dns.servers.is_empty()) else {
        return Ok(None);
    };
    let servers = dns
        .servers
        .iter()
        .map(|server| {
            let ip: std::net::IpAddr = server.address.parse().map_err(|_| {
                PolicyError::unbindable(format!("a DNS server address {}", server.address))
            })?;
            let port = match server.port {
                None => DNS_PORT,
                Some(port) => u16::try_from(port)
                    .ok()
                    .filter(|port| *port > 0)
                    .ok_or_else(|| PolicyError::unbindable(format!("a DNS server port {port}")))?,
            };
            Ok(SocketAddr::new(ip, port))
        })
        .collect::<Result<Vec<_>>>()?;
    DnsServers::new(servers)
        .map(Some)
        .map_err(|error| PolicyError::unbindable(error.to_string()))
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
