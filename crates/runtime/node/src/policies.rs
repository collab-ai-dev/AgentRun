//! The node's network policy catalog: what the node knows of each tenant's policies, filled from
//! the cell and read by every start, take and egress worker.
//!
//! - A **tenant scope** is the tenant's catalog as the node synchronized it: the sync cursor, each
//!   version it names (its content digest, state and revision), the mandatory epoch (which never
//!   moves backwards), whether the tenant's authority is revoked, and its ceiling pin.
//! - **Content** is held by digest as a canonical policy, checked against the digest its version
//!   names. A content that was used stays resident while anything names it: a hit performs no
//!   I/O. A content object alone grants no authority; a version of the tenant's scope does.
//! - **Hints** are the cell's preparation hints (`network-policies:prepare`): at most
//!   [`MAX_QUEUED_TENANTS`] tenants wait, a newer hint of a tenant replaces its older one, and a
//!   hint whose synchronization failed is queued again unless a newer one came.
//! - The **sync gate** lets [`MAX_SYNCS`] tenants synchronize at once, one sync per tenant.
//! - Scopes and contents are kept under the catalog's directory (`scopes/<tenant>.json`,
//!   `contents/<digest>`), each written whole by a rename, by the maintenance pass. A start reads
//!   the scopes; a content is read at its first use and checked against the digest that names it.
//!
//! - **Bindings** name what a run's egress is judged by: a start resolves its network's pins (its
//!   restrictions, its grants, the tenant's ceiling) and inline content into a composition, and
//!   the binding is named by its effective digest (the composition, the inspection profile, the
//!   node's deny set and the DNS servers). The egress workers and the policy table resolve an
//!   admission's digest to its binding here; a binding is kept (`bindings/<digest>.json`) so a
//!   restart restates the admissions of the runs that survive it. A binding and its contents are
//!   on file before a run's admission names them ([`PolicyCatalog::keep_now`]), so a process that
//!   is killed at any moment leaves no run whose policy nobody can tell; one whose file does not
//!   read comes back from what the run's row states ([`PolicyCatalog::restate`]).
//! - **Unused** contents and bindings, which no row, warm profile or tenant's scope names and
//!   nothing used for [`UNUSED_FOR`], are dropped ([`PolicyCatalog::sweep`]).
//!
//! The transport is the caller's: [`PolicyCatalog::sync_request`] builds the call of one tenant,
//! [`PolicyCatalog::apply_sync`] takes its answer, [`PolicyCatalog::missing_contents`] names the
//! contents to read and [`PolicyCatalog::insert_document`] takes each.

mod kept;

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_net::DnsServers;
use agentrun_network_policy::{
    Audit, CanonicalPolicy, Composition, InspectionProfile, PolicyDigest,
};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::{Location, Snafu};

use self::kept::KeptObjects;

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
pub const PERSIST_PER_PASS: usize = 256;

/// The time after which a maintenance pass persists no more.
pub const PERSIST_TIME: Duration = Duration::from_millis(50);

/// How long an object that nothing names is held after its last use: a start names what it bound
/// in its row long before.
pub const UNUSED_FOR: Duration = Duration::from_secs(3_600);

/// The time between two sweeps of unused objects.
pub const SWEEP_EVERY: Duration = Duration::from_secs(600);

/// The format of a kept binding.
const BINDING_VERSION: u32 = 1;

/// The most bytes of a kept binding's file.
const MAX_BINDING_BYTES: usize = 16 * 1024;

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

    #[snafu(display("the policy audits, and the node has no network.audit.file"))]
    Unaudited {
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
            PolicyError::RefusedServer { .. } | PolicyError::Unaudited { .. } => {
                StatusCode::Internal(InternalCode::Unsupported)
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

/// A binding as it is kept: all that its effective digest is computed from, so a file that says
/// something else than its name is found out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptBinding {
    version: u32,
    restrictions: Vec<PolicyDigest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grants: Option<Vec<PolicyDigest>>,
    inspected: bool,
    /// The digest of the deny set the node had as it bound this: a later start may have another.
    deny_set: PolicyDigest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dns: Option<DnsServers>,
}

impl KeptBinding {
    /// The binding's name.
    fn effective(&self) -> PolicyDigest {
        let profile = if self.inspected {
            InspectionProfile::HttpTlsSni
        } else {
            InspectionProfile::Packet
        };
        let composition =
            agentrun_net::composition_digest(&self.restrictions, self.grants.as_deref());
        let deny_set = self.deny_set.as_bytes();
        agentrun_net::effective_digest(&composition, profile, deny_set, self.dns.as_ref())
    }

    /// The binding `bytes` keep under the name `digest`.
    fn read(bytes: &[u8], digest: &PolicyDigest) -> std::result::Result<Self, String> {
        if bytes.len() > MAX_BINDING_BYTES {
            return Err(format!("{} bytes", bytes.len()));
        }
        let kept: KeptBinding = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if kept.version != BINDING_VERSION {
            return Err(format!("version {}", kept.version));
        }
        let effective = kept.effective();
        if effective != *digest {
            return Err(format!("it holds the binding {effective}"));
        }
        Ok(kept)
    }

    fn components(&self) -> impl Iterator<Item = &PolicyDigest> {
        self.restrictions.iter().chain(self.grants.iter().flatten())
    }

    fn servers(&self) -> &[SocketAddr] {
        self.dns.as_ref().map_or(&[], DnsServers::servers)
    }
}

/// An object in memory and when it was last asked for.
#[derive(Debug)]
struct Resident<T> {
    object: T,
    used: Instant,
}

impl<T> Resident<T> {
    fn new(object: T) -> Self {
        let used = Instant::now();
        Resident { object, used }
    }

    /// The object, asked for now.
    fn ask(&mut self) -> &T {
        self.used = Instant::now();
        &self.object
    }
}

/// What the rows and the warm profiles of the node name, which a sweep leaves.
#[derive(Debug, Default)]
pub struct NamedPolicies {
    bindings: AHashSet<PolicyDigest>,
    contents: AHashSet<PolicyDigest>,
}

impl NamedPolicies {
    /// Names the binding of the effective digest `effective`.
    pub fn binding(&mut self, effective: &str) {
        self.bindings.extend(PolicyDigest::parse(effective));
    }

    /// Names every content of a network as its row states it: a resume binds them again.
    pub fn stated(&mut self, policy: &internal::NetworkPolicyBinding) {
        let pins = pins_of(policy).map(|pin| pin.content_digest.as_str());
        let named = pins.chain(policy.inline_digest.as_deref());
        self.contents
            .extend(named.filter_map(|digest| PolicyDigest::parse(digest).ok()));
    }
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
    /// The directory of the scopes; none keeps nothing.
    scopes: Option<PathBuf>,
    state: Mutex<State>,
    contents: Mutex<AHashMap<PolicyDigest, Resident<Arc<CanonicalPolicy>>>>,
    kept_contents: KeptObjects,
    hints: Mutex<Hints>,
    syncing: Mutex<AHashSet<TenantId>>,
    /// Woken whenever a place in the sync gate frees.
    freed: tokio::sync::Notify,
    /// The starts that wait for a place in the sync gate.
    waiters: std::sync::atomic::AtomicUsize,
    bindings: Mutex<AHashMap<PolicyDigest, Resident<KeptBinding>>>,
    kept_bindings: KeptObjects,
    /// When the catalog was opened and when it was swept last.
    swept: Mutex<(Instant, Instant)>,
    /// The digest of the node's deny set, which every effective digest names.
    deny_set: Mutex<[u8; 32]>,
    /// The node's check of a network's DNS servers; none checks only their form.
    server_check: Mutex<Option<ServerCheck>>,
    /// Whether the node has a file for the records of a policy that audits.
    audits: AtomicBool,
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
        PolicyCatalog::over(None, KeptObjects::default(), KeptObjects::default())
    }

    fn over(
        scopes: Option<PathBuf>,
        kept_contents: KeptObjects,
        kept_bindings: KeptObjects,
    ) -> Self {
        let now = Instant::now();
        PolicyCatalog {
            inner: Arc::new(CatalogInner {
                scopes,
                state: Mutex::new(State::default()),
                contents: Mutex::new(AHashMap::new()),
                kept_contents,
                hints: Mutex::new(Hints::default()),
                syncing: Mutex::new(AHashSet::new()),
                freed: tokio::sync::Notify::new(),
                waiters: std::sync::atomic::AtomicUsize::new(0),
                bindings: Mutex::new(AHashMap::new()),
                kept_bindings,
                swept: Mutex::new((now, now)),
                deny_set: Mutex::new([0; 32]),
                server_check: Mutex::new(None),
                audits: AtomicBool::new(true),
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

    /// States whether the node has an audit file: without one no network is bound whose policy
    /// audits.
    pub fn set_audits(&self, audits: bool) {
        self.inner.audits.store(audits, Ordering::Relaxed);
    }

    /// Refuses a `composition` whose records the node has no file for.
    fn check_audit(&self, composition: &Composition) -> Result<()> {
        if composition.audit() != Audit::None && !self.inner.audits.load(Ordering::Relaxed) {
            return UnauditedSnafu.fail();
        }
        Ok(())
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

    /// The catalog kept under `dir`: its scopes, and the names of the contents and bindings, each
    /// of which is read at its first use. A scope that does not read is left in place and
    /// counted; it is synchronized again.
    pub fn open(dir: &Path) -> Result<(Self, usize)> {
        let scopes = dir.join("scopes");
        std::fs::create_dir_all(&scopes).map_err(PolicyError::io("create", &scopes))?;
        let catalog = PolicyCatalog::over(
            Some(scopes.clone()),
            KeptObjects::open(dir.join("contents"), "")?,
            KeptObjects::open(dir.join("bindings"), ".json")?,
        );
        let mut skipped = 0;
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

    /// The content of a digest, where the node holds it: read from its file at its first use.
    pub fn content(&self, digest: &PolicyDigest) -> Option<Arc<CanonicalPolicy>> {
        if let Some(held) = self.inner.contents.lock().get_mut(digest) {
            return Some(Arc::clone(held.ask()));
        }
        let policy = self.inner.kept_contents.read(digest, |bytes| {
            CanonicalPolicy::from_canonical_bytes_checked(bytes, digest)
                .map_err(|error| error.to_string())
        })?;
        Some(self.insert(policy))
    }

    /// Whether the node holds the content of a digest, in memory or on file.
    fn holds_content(&self, digest: &str) -> bool {
        PolicyDigest::parse(digest).is_ok_and(|digest| {
            self.inner.contents.lock().contains_key(&digest)
                || self.inner.kept_contents.holds(&digest)
        })
    }

    /// The content of a digest's text, where it parses and the node holds it.
    pub fn content_of(&self, digest: &str) -> Option<Arc<CanonicalPolicy>> {
        PolicyDigest::parse(digest)
            .ok()
            .and_then(|digest| self.content(&digest))
    }

    /// The contents in memory.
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
        let mut missing: Vec<String> = Vec::new();
        for digest in wanted {
            if missing.len() >= most {
                break;
            }
            if !self.holds_content(&digest) && !missing.contains(&digest) {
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

    /// Takes the canonical `bytes` a checkpoint carries for `digest`, once they match the digest.
    pub fn insert_canonical(&self, digest: &str, bytes: &[u8]) -> Result<Arc<CanonicalPolicy>> {
        let policy = CanonicalPolicy::from_canonical_bytes_checked(bytes, &digest_of(digest)?)
            .map_err(|error| PolicyError::invalid(error.to_string()))?;
        Ok(self.insert(policy))
    }

    /// Holds a content object: resident while anything names it.
    pub fn insert(&self, policy: CanonicalPolicy) -> Arc<CanonicalPolicy> {
        let digest = *policy.digest();
        let mut contents = self.inner.contents.lock();
        if let Some(held) = contents.get_mut(&digest) {
            return Arc::clone(held.ask());
        }
        let policy = Arc::new(policy);
        contents.insert(digest, Resident::new(Arc::clone(&policy)));
        drop(contents);
        self.inner.kept_contents.owe(digest);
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
            // The digest is the cell's own, of this document: a content held under it is the one
            // meant, so a burst of starts of one template compiles it once.
            (Some(document), Some(digest)) => Some(match self.content_of(digest) {
                Some(held) => held,
                None => self.insert(canonical_of(document, digest).map_err(unbindable)?),
            }),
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
        self.check_audit(&composition)?;
        restrictions.extend(composition.inline().cloned());
        restrictions.extend(composition.ceiling().cloned());
        Ok(self.hold(restrictions, grants, profile, dns))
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
        self.check_audit(&composition)?;
        Ok(self.hold(inline.into_iter().collect(), None, profile, dns))
    }

    /// Names a composition by its effective digest and holds it.
    fn hold(
        &self,
        restrictions: Vec<Arc<CanonicalPolicy>>,
        grants: Option<Vec<Arc<CanonicalPolicy>>>,
        profile: InspectionProfile,
        dns: Option<DnsServers>,
    ) -> BoundPolicy {
        let digests = |policies: &[Arc<CanonicalPolicy>]| {
            let digests = policies.iter().map(|policy| *policy.digest());
            digests.collect::<Vec<_>>()
        };
        let kept = KeptBinding {
            version: BINDING_VERSION,
            restrictions: digests(&restrictions),
            grants: grants.as_deref().map(digests),
            inspected: profile.inspects(),
            deny_set: self.deny_set(),
            dns,
        };
        let servers = kept.servers().to_vec();
        BoundPolicy {
            effective: self.hold_binding(kept),
            restrictions,
            grants,
            inspected: profile.inspects(),
            dns: servers,
        }
    }

    fn deny_set(&self) -> PolicyDigest {
        PolicyDigest::from_bytes(*self.inner.deny_set.lock())
    }

    fn hold_binding(&self, kept: KeptBinding) -> PolicyDigest {
        let effective = kept.effective();
        let mut bindings = self.inner.bindings.lock();
        match bindings.get_mut(&effective) {
            Some(held) => {
                held.ask();
            }
            None => {
                bindings.insert(effective, Resident::new(kept));
                drop(bindings);
                self.inner.kept_bindings.owe(effective);
            }
        }
        effective
    }

    /// The binding of an effective digest as it is kept, read from its file at its first use.
    fn held_binding(&self, digest: &PolicyDigest) -> Option<KeptBinding> {
        if let Some(held) = self.inner.bindings.lock().get_mut(digest) {
            return Some(held.ask().clone());
        }
        let read = |bytes: &[u8]| KeptBinding::read(bytes, digest);
        let kept = self.inner.kept_bindings.read(digest, read)?;
        self.hold_binding(kept.clone());
        Some(kept)
    }

    /// The binding an admission's effective digest names, where the node bound it and holds
    /// every content it names.
    pub fn binding(&self, effective: &str) -> Option<BoundPolicy> {
        let digest = PolicyDigest::parse(effective).ok()?;
        let kept = self.held_binding(&digest)?;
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
            dns: kept.servers().to_vec(),
        })
    }

    /// Writes the binding `effective` names and its contents where they are not kept yet: before
    /// a run's admission names it, on a thread that may block. What cannot be written is logged
    /// and waits for the maintenance pass; the start goes on.
    pub fn keep_now(&self, effective: &str) {
        if let Ok(digest) = PolicyDigest::parse(effective) {
            self.keep_whole(&digest);
        }
    }

    /// Keeps a binding after its contents, so one that is on file has them there.
    fn keep_whole(&self, digest: &PolicyDigest) -> bool {
        if self.inner.kept_bindings.holds(digest) {
            return false;
        }
        let Some(kept) = self.held_binding(digest) else {
            return false;
        };
        for content in kept.components() {
            self.keep_content(content);
        }
        let bytes = || serde_json::to_vec(&kept).ok();
        self.inner.kept_bindings.keep(digest, bytes)
    }

    fn keep_content(&self, digest: &PolicyDigest) -> bool {
        let bytes = || Some(self.content(digest)?.canonical_bytes().as_bytes().to_vec());
        self.inner.kept_contents.keep(digest, bytes)
    }

    /// Holds the binding `effective` again from the network its run's row states, where its file
    /// does not read. Answers whether the node holds the binding; its contents may still be
    /// missing, which [`PolicyCatalog::hint`] asks the cell for.
    pub fn restate(&self, effective: &str, network: &internal::NodeEffectiveNetwork) -> bool {
        let Ok(digest) = PolicyDigest::parse(effective) else {
            return false;
        };
        if self.held_binding(&digest).is_some() {
            return true;
        }
        let policy = &network.policy;
        let components = |digests: Vec<&str>| {
            let digests = digests.into_iter().map(PolicyDigest::parse);
            digests.collect::<std::result::Result<Vec<_>, _>>().ok()
        };
        let of = |pins: &[internal::NetworkPolicyPin]| {
            components(pins.iter().map(|pin| pin.content_digest.as_str()).collect())
        };
        let restated = || {
            let mut restrictions = of(&policy.restrictions)?;
            restrictions.extend(components(
                policy.inline_digest.as_deref().into_iter().collect(),
            )?);
            restrictions.extend(of(policy.ceiling.as_slice())?);
            let grants = match &policy.grants {
                Some(grants) => Some(of(grants)?),
                None => None,
            };
            Some(KeptBinding {
                version: BINDING_VERSION,
                restrictions,
                grants,
                inspected: inspection(network.inspection).inspects(),
                deny_set: self.deny_set(),
                dns: dns_servers(network.dns.as_ref()).ok()?,
            })
        };
        // Bound under a deny set of an earlier start, it has a name nobody can compute any more.
        match restated().filter(|kept| kept.effective() == digest) {
            Some(kept) => {
                self.hold_binding(kept);
                true
            }
            None => false,
        }
    }

    /// The references of a stated network whose contents the node does not hold.
    pub fn missing_of(
        &self,
        policy: &internal::NetworkPolicyBinding,
    ) -> Vec<internal::NetworkPolicyReference> {
        pins_of(policy)
            .filter(|pin| !self.holds_content(&pin.content_digest))
            .map(|pin| pin.reference.clone())
            .take(MAX_REQUIRED)
            .collect()
    }

    // ---------------------------------------------------------------- the sweep

    /// Whether [`SWEEP_EVERY`] passed since the last sweep.
    pub fn sweep_is_due(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.inner.swept.lock().1) >= SWEEP_EVERY
    }

    /// Drops every binding and content that nothing in `named`, no tenant's scope and no binding
    /// that stays names, and that was not used for [`UNUSED_FOR`]; what was not used since the
    /// catalog was opened counts as used then. A content that is on file and that nothing holds
    /// leaves the memory alone after that time. Answers what was dropped.
    pub fn sweep(&self, named: &NamedPolicies, now: Instant) -> usize {
        let inner = &self.inner;
        let opened = {
            let mut swept = inner.swept.lock();
            swept.1 = now;
            swept.0
        };
        let idle = |used: Instant| now.saturating_duration_since(used) >= UNUSED_FOR;
        // Read once, whatever the number of sweeps: a binding is a few hundred bytes.
        for digest in inner.kept_bindings.names() {
            if inner.bindings.lock().contains_key(&digest) {
                continue;
            }
            let read = |bytes: &[u8]| KeptBinding::read(bytes, &digest);
            if let Some(object) = inner.kept_bindings.read(&digest, read) {
                let resident = Resident {
                    object,
                    used: opened,
                };
                inner.bindings.lock().entry(digest).or_insert(resident);
            }
        }
        let mut wanted = named.contents.clone();
        let mut dropped = 0;
        let mut gone = Vec::new();
        inner.bindings.lock().retain(|digest, held| {
            let stays = named.bindings.contains(digest) || !idle(held.used);
            if stays {
                wanted.extend(held.object.components());
                return true;
            }
            dropped += 1;
            if inner.kept_bindings.forget(digest) {
                gone.push(*digest);
            }
            false
        });
        for digest in gone {
            inner.kept_bindings.unlink(&digest);
        }
        for scope in inner.state.lock().scopes.values() {
            let versions = scope.versions.values().filter(|view| view.keeps_bindings());
            let versions = versions.map(|view| view.content_digest.as_str());
            let ceiling = scope.ceiling.iter().map(|pin| pin.content_digest.as_str());
            let digests = versions.chain(ceiling);
            wanted.extend(digests.filter_map(|digest| PolicyDigest::parse(digest).ok()));
        }
        let mut gone = Vec::new();
        {
            let mut held = inner.contents.lock();
            held.retain(|digest, content| {
                if !idle(content.used) {
                    return true;
                }
                if !wanted.contains(digest) {
                    dropped += 1;
                    if inner.kept_contents.forget(digest) {
                        gone.push(*digest);
                    }
                    return false;
                }
                !inner.kept_contents.holds(digest) || Arc::strong_count(&content.object) > 1
            });
            if idle(opened) {
                for digest in inner.kept_contents.names() {
                    if !held.contains_key(&digest)
                        && !wanted.contains(&digest)
                        && inner.kept_contents.forget(&digest)
                    {
                        dropped += 1;
                        gone.push(digest);
                    }
                }
            }
        }
        for digest in gone {
            inner.kept_contents.unlink(&digest);
        }
        dropped
    }

    /// Checks a live update from the binding `current` (an effective digest) to `next`: a live
    /// update keeps the DNS servers, so one that changes them is refused as invalid, and one
    /// from a binding the node does not hold is refused as `network_unavailable` (it cannot
    /// tell the servers are kept).
    pub fn check_update(&self, current: &str, next: &BoundPolicy) -> Result<()> {
        let digest = PolicyDigest::parse(current)
            .map_err(|error| PolicyError::unavailable(format!("the binding {current}: {error}")))?;
        let Some(kept) = self.held_binding(&digest) else {
            return Err(PolicyError::unavailable(format!(
                "the binding {current} the run is admitted under is not held here"
            )));
        };
        if kept.servers() != next.dns {
            return Err(PolicyError::unbindable(
                "a live update keeps the DNS servers: this one changes them",
            ));
        }
        Ok(())
    }

    /// The bindings in memory.
    pub fn binding_count(&self) -> usize {
        self.inner.bindings.lock().len()
    }

    // ---------------------------------------------------------------- persistence

    /// Writes up to `most` contents, bindings and scopes not yet kept, each whole by a rename,
    /// until [`PERSIST_TIME`] is over; one that fails is queued again. Answers what was written.
    pub fn persist(&self, most: usize) -> usize {
        let inner = &self.inner;
        let Some(dir) = inner.scopes.as_deref() else {
            return 0;
        };
        let until = Instant::now() + PERSIST_TIME;
        let mut written = 0;
        for kind in [&inner.kept_contents, &inner.kept_bindings] {
            let is_content = std::ptr::eq(kind, &inner.kept_contents);
            let mut owed = kind.take_owed(most).into_iter();
            for digest in owed.by_ref() {
                written += usize::from(if is_content {
                    self.keep_content(&digest)
                } else {
                    self.keep_whole(&digest)
                });
                if Instant::now() >= until {
                    break;
                }
            }
            owed.for_each(|digest| kind.owe(digest));
        }
        if Instant::now() >= until {
            return written;
        }
        let scopes: Vec<(TenantId, Scope)> = {
            let mut state = inner.state.lock();
            let take = most.min(state.dirty.len());
            let tenants: Vec<TenantId> = state.dirty.drain(..take).collect();
            tenants
                .into_iter()
                .filter_map(|tenant| Some((tenant, state.scopes.get(&tenant)?.clone())))
                .collect()
        };
        for (tenant, scope) in scopes {
            let path = dir.join(format!("{tenant}.json"));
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
        !self.inner.kept_contents.owes()
            && !self.inner.kept_bindings.owes()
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
