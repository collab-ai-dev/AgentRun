//! `ApiServer`: one replica, composed from its configuration.
//!
//! **Boot.** Read every secret; within `boot_store_deadline_ms` read the policy snapshot, the node
//! registry and the tools releases from the store, register each configured tenant, and send the
//! policies that differ from the ones it holds. When the store does not answer in time, take the
//! same answers from the boot snapshot file; a configured tenant the file does not name waits for
//! the store. With no file the replica does not start.
//!
//! **Reload.** On `SIGHUP` the replica reads its configuration and secrets again and installs all
//! of it or none of it: added tenants (registered first), new fairness terms, new credential
//! tables, rate limits, node admissions, the store token and the toolkit seal keys. Only a tenant
//! the file adds makes a reload wait for the store: a revocation acts at once, and the changed
//! policies follow in the background. A reload that changes another setting, removes a tenant,
//! names a secret it cannot read, adds a tenant the store does not register, or states a tenant's
//! authority older than the store's is refused whole and the running tables stay. A tenant that
//! waits for the store never fails a reload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::{DerivedConfig, QuotaCounter};
use agentrun_cp_e2b::{E2bKey, FacadeConfig, KEYS_PER_TENANT_MAX, PathPrefix, SdkDomain};
use agentrun_cp_placement::worker::StockEnds;
use agentrun_domain::ReturnMargin;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{NodeId, TenantId};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models as internal;
use agentrun_internal_api::seal::SealKeys;
use agentrun_metrics::Registry;
use agentrun_scheduling::{Share, TenantTerms, Weight};
use ahash::{AHashMap, AHashSet};
use axum::Router;
use parking_lot::Mutex;
use tokio::signal::unix::Signal;
use tokio_util::sync::CancellationToken;

use crate::audit::Audit;
use crate::auth::{Auth, Tables};
use crate::body::BodyMemory;
use crate::boot::{BootSnapshot, KeptSnapshot};
use crate::catalog::Catalog;
use crate::clock::Clock;
use crate::config::{MigrationSection, ServerConfig, TenantSection};
use crate::create::{CreateBoundary, CreateSettings};
use crate::derived::{AnyBackend, Derived};
use crate::error::{ApiError, Result};
use crate::events::{OperationWatch, StreamBounds};
use crate::facade::FacadeService;
use crate::facts::{FactDialer, FactPlane};
use crate::keyring::{Credential, Keyring, Role, tokens_of};
use crate::list::{ListSettings, Lister};
use crate::metrics::{API_EVENTS, API_REQUESTS, ApiEvent};
use crate::nodes::{NodeAdmissions, NodeClient, NodeTable};
use crate::owner::OwnerResolution;
use crate::placement::{Placer, StrayReaper};
use crate::policy::PolicyHolder;
use crate::proofs::ObjectProofs;
use crate::push::{AT_ONCE, PolicyPush, Wanted, each, goes_back};
use crate::quota::{QuotaGate, StockCharges};
use crate::rate::TenantRate;
use crate::registry::{NodeRegistry, ReadStart};
use crate::releases::SnapshotReleases;
use crate::replicas::ReplicaCount;
use crate::resources::Resources;
use crate::routes::{Served, Shared, State};
use crate::service::ApiService;
use crate::store::StoreClient;
use crate::tasks::Tasks;
use crate::tickets::{TicketIssue, check_listed, issuer_of};
use crate::tools::ToolsCatalog;
use crate::transport::PeerTransport;

/// How often the policy snapshot is polled.
pub const POLICY_REFRESH: Duration = Duration::from_secs(5);

/// How often the node registry's feed is read, and the longest pause while the store is away.
pub const NODES_REFRESH: Duration = Duration::from_secs(1);
const NODES_REFRESH_MAX: Duration = Duration::from_secs(10);

/// How often a replica counts the templates that a node class of the cell cannot start fast.
const COVERAGE_REFRESH: Duration = Duration::from_secs(60);

/// How often a registry nobody can read is logged.
const NODES_WARN_EVERY: Duration = Duration::from_secs(60);

/// How often the tools releases are read.
pub const TOOLS_REFRESH: Duration = Duration::from_secs(5);

/// The pauses between tries to register the tenants that wait for the store: the first and the
/// longest.
const REGISTER_PAUSES: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(60));

/// Placement uses a node's facts for at most this long.
pub const PLACEMENT_MAX_STALENESS_SECS: u64 = 15;

/// Where secrets come from.
pub trait SecretSource: Send + Sync + std::fmt::Debug + 'static {
    /// Reads a secret file.
    fn read(&self, path: &Path) -> Result<Vec<u8>>;
}

/// Secret files on disk, under the secret-file rules: a regular file of at most 16 KiB with no
/// group or other permission, opened without following a symbolic link.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileSecrets;

impl SecretSource for FileSecrets {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        agentrun_tls::read_secret_file(path).map_err(|source| ApiError::Secret {
            what: path.display().to_string(),
            source,
            location: snafu::location!(),
        })
    }
}

/// Secrets held in memory, by path: a replica composed in a test or in process.
#[derive(Clone, Debug, Default)]
pub struct MapSecrets {
    files: Arc<Mutex<AHashMap<PathBuf, Vec<u8>>>>,
}

impl MapSecrets {
    /// No secret.
    pub fn new() -> Self {
        Self::default()
    }

    /// Holds `content` at `path`.
    pub fn put(&self, path: impl Into<PathBuf>, content: impl Into<Vec<u8>>) {
        self.files.lock().insert(path.into(), content.into());
    }
}

impl SecretSource for MapSecrets {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        self.files.lock().get(path).cloned().ok_or_else(|| {
            ApiError::config(format!("the secret {} cannot be read", path.display()))
        })
    }
}

/// Builds the placement step once the node table, the node client and what gives back the charge
/// of stock that ended with its take exist.
pub type PlacerFactory = Box<
    dyn FnOnce(&Arc<NodeTable>, &Arc<NodeClient>, Arc<dyn StockEnds>) -> Result<Arc<dyn Placer>>
        + Send,
>;

/// What a replica runs over besides its configuration.
pub struct Parts {
    /// How the store and the nodes are reached.
    pub transport: Arc<dyn PeerTransport>,
    /// The clocks.
    pub clock: Arc<dyn Clock>,
    /// The registry the metrics route encodes.
    pub registry: &'static Registry,
    /// Where secrets are read.
    pub secrets: Arc<dyn SecretSource>,
    /// The derived state's backend.
    pub derived: AnyBackend,
    /// How a node's fact service is reached; none follows no node.
    pub facts: Option<Arc<dyn FactDialer>>,
    /// The placement step.
    pub placer: PlacerFactory,
    /// The node table, empty: what guards the dials of the transports asks it.
    pub nodes: Arc<NodeTable>,
}

impl std::fmt::Debug for Parts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parts").finish_non_exhaustive()
    }
}

/// Every secret a configuration names, read.
#[derive(Clone)]
struct Secrets {
    store_token: Arc<str>,
    ticket_seed: String,
    /// Each tenant's bearers and its E2B keys.
    tenants: Vec<(Vec<Vec<u8>>, Vec<E2bKey>)>,
    nodes: Vec<(Vec<Vec<u8>>, Arc<str>)>,
    services: Vec<(Role, Vec<Vec<u8>>)>,
    toolkit_seal: SealKeys,
    /// Each toolkit seal key's text, which no identity may hold.
    toolkit_seal_texts: Vec<Vec<u8>>,
}

fn utf8(what: &str, bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| ApiError::config(format!("{what} is not UTF-8")))
}

fn single_token(what: &str, bytes: &[u8]) -> Result<Arc<str>> {
    let mut tokens = tokens_of(what, bytes)?;
    if tokens.len() != 1 {
        return Err(ApiError::config(format!(
            "{what} holds more than one token"
        )));
    }
    let token = tokens.pop().unwrap_or_default();
    Ok(Arc::from(utf8(what, token)?))
}

/// The E2B keys of a tenant's key file: one a line, as in a token file, and at most
/// [`KEYS_PER_TENANT_MAX`]. A second one lets the tenant's clients move to it one by one.
fn e2b_keys(what: &str, text: &[u8]) -> Result<Vec<E2bKey>> {
    let lines = tokens_of(what, text)?;
    if lines.len() > KEYS_PER_TENANT_MAX {
        return Err(ApiError::config(format!(
            "{what} holds {} keys, and at most {KEYS_PER_TENANT_MAX}",
            lines.len()
        )));
    }
    lines
        .iter()
        .map(|line| {
            E2bKey::parse(line).map_err(|error| ApiError::config(format!("{what}: {error}")))
        })
        .collect()
}

fn read_secrets(config: &ServerConfig, source: &dyn SecretSource) -> Result<Secrets> {
    // What a file is of, with its path, as a refusal names it; and its bytes.
    let read = |what: &str, path: &Path| -> Result<(String, Vec<u8>)> {
        Ok((format!("{what} {}", path.display()), source.read(path)?))
    };
    let (what, bytes) = read("store.token_file", &config.store.token_file)?;
    let store_token = single_token(&what, &bytes)?;
    let (what, bytes) = read("ticket.signing_seed_file", &config.ticket.signing_seed_file)?;
    let ticket_seed = utf8(&what, bytes)?;
    if ticket_seed.trim().is_empty() {
        return Err(ApiError::config(format!("{what} is empty")));
    }
    let mut tenants = Vec::with_capacity(config.tenants.len());
    for tenant in &config.tenants {
        let what = format!("tenant {}'s token_file", tenant.name);
        let (what, bytes) = read(&what, &tenant.token_file)?;
        let bearers = tokens_of(&what, &bytes)?;
        let e2b = match &tenant.e2b_key_file {
            Some(path) => {
                let what = format!("tenant {}'s e2b_key_file", tenant.name);
                let (what, bytes) = read(&what, path)?;
                e2b_keys(&what, &bytes)?
            }
            None => Vec::new(),
        };
        tenants.push((bearers, e2b));
    }
    let mut nodes = Vec::with_capacity(config.nodes.len());
    for node in &config.nodes {
        let what = format!("node {}'s identity_token_file", node.node_id);
        let (what, bytes) = read(&what, &node.identity_token_file)?;
        let identity = tokens_of(&what, &bytes)?;
        let what = format!("node {}'s control_token_file", node.node_id);
        let (what, bytes) = read(&what, &node.control_token_file)?;
        nodes.push((identity, single_token(&what, &bytes)?));
    }
    let mut services = Vec::new();
    let migration = config.migration.as_ref().map(MigrationSection::service);
    for (role, section) in [
        (Role::DataPlane, &config.data_plane),
        (Role::WarmController, &config.warm_controller),
        (Role::Migrator, &migration),
        (Role::MetricsScraper, &config.metrics_scraper),
        (Role::Operator, &config.operator),
    ] {
        if let Some(section) = section {
            let what = format!("{}.token_file", role.as_str());
            let (what, bytes) = read(&what, &section.token_file)?;
            services.push((role, tokens_of(&what, &bytes)?));
        }
    }
    let (toolkit_seal, toolkit_seal_texts) = match &config.toolkits {
        Some(section) => {
            let (what, bytes) = read("toolkits.seal_key_file", &section.seal_key_file)?;
            let text = utf8(&what, bytes)?;
            let keys = SealKeys::parse(&text)
                .map_err(|error| ApiError::config(format!("{what}: {error}")))?;
            let texts = text
                .split_ascii_whitespace()
                .map(|key| key.as_bytes().to_vec())
                .collect();
            (keys, texts)
        }
        None => (SealKeys::default(), Vec::new()),
    };
    Ok(Secrets {
        store_token,
        ticket_seed,
        tenants,
        nodes,
        services,
        toolkit_seal,
        toolkit_seal_texts,
    })
}

/// Checks everything of a configuration that a start reads from other files: each secret by the
/// rules of its file, no secret under two identities, the ticket key, the seal keys. It asks nobody.
pub fn check_secrets(config: &ServerConfig, source: &dyn SecretSource) -> Result<()> {
    let secrets = read_secrets(config, source)?;
    // A tenant without an ID holds its place in the tables: which one it is does not matter here.
    tables(config, &secrets, &BTreeMap::new())?;
    for tenant in &config.tenants {
        terms_of(tenant)?;
    }
    let key = issuer_of(
        &config.ticket.signing_key_id,
        &secrets.ticket_seed,
        config.api_server.ticket_ttl_secs,
    )?;
    check_listed(&key.issuer_key(), config.ticket.verifiers()?.as_ref())
}

/// The credential tables and node admissions of a configuration whose registered tenants are
/// `ids`; a tenant without an ID waits for the store.
fn tables(
    config: &ServerConfig,
    secrets: &Secrets,
    ids: &BTreeMap<String, TenantId>,
) -> Result<(Tables, NodeAdmissions)> {
    let mut keyring = Keyring::new();
    let mut revoked = AHashSet::new();
    for (section, (bearers, keys)) in config.tenants.iter().zip(&secrets.tenants) {
        let (credential, facade) = match ids.get(&section.name) {
            Some(tenant) => {
                if section.revoked {
                    revoked.insert(*tenant);
                }
                let (tenant, epoch) = (*tenant, section.auth_epoch);
                (
                    Credential::Tenant { tenant, epoch },
                    Credential::E2bKey { tenant, epoch },
                )
            }
            None => {
                let name = section.name.clone();
                (
                    Credential::PendingTenant { name: name.clone() },
                    Credential::PendingE2bKey { name },
                )
            }
        };
        for key in keys {
            keyring.insert(key.as_bytes(), facade.clone())?;
        }
        for bearer in bearers {
            keyring.insert(bearer, credential.clone())?;
        }
    }
    for (role, tokens) in &secrets.services {
        for token in tokens {
            keyring.insert(token, Credential::Role(*role))?;
        }
    }
    let mut admissions = NodeAdmissions::new();
    for (section, (identity, control)) in config.nodes.iter().zip(&secrets.nodes) {
        let node = NodeId::parse(&section.node_id)
            .map_err(|e| ApiError::config(format!("node {}: {e}", section.node_id)))?;
        for token in identity {
            keyring.insert(token, Credential::Node(node.clone()))?;
        }
        let instance = agentrun_identity::Uuid::parse(&section.instance_uid)
            .map_err(|_| ApiError::config(format!("node {}: instance_uid", section.node_id)))?;
        admissions.admit(node, instance, Arc::clone(control));
    }
    for (section, (_, control)) in config.nodes.iter().zip(&secrets.nodes) {
        keyring.forbid(
            control.as_bytes(),
            format!("the control token of node {}", section.node_id),
        )?;
    }
    keyring.forbid(secrets.store_token.as_bytes(), "the store token")?;
    for key in &secrets.toolkit_seal_texts {
        keyring.forbid(key, "a toolkit seal key")?;
    }
    Ok((Tables { keyring, revoked }, admissions))
}

/// The policy the store keeps for a configured tenant.
pub fn policy_of(section: &TenantSection, tenant: TenantId, now_ms: u64) -> internal::TenantPolicy {
    internal::TenantPolicy {
        tenant_id: tenant.to_string(),
        auth_epoch: section.auth_epoch,
        network_ceiling: section.network_ceiling.as_ref().map(|r| r.model()),
        revoked: section.revoked,
        quota_mode: section.quota_mode.0,
        quota_limit: section.quota_limit,
        quota_margin: section.quota_margin,
        redis_degrade: section.redis_degrade.0,
        local_bucket_capacity: section.local_bucket_capacity,
        local_refill_per_second: section.local_refill_per_second,
        archive_target: section.archive_target.0,
        archive_after_secs: section.archive_after_secs,
        artifact_sharing: section.artifact_sharing.0,
        fork_max: section.fork_max,
        sandbox_vcpus_max: section.sandbox_vcpus_max,
        sandbox_mem_mib_max: section.sandbox_mem_mib_max,
        default_class: section.default_class.0,
        max_class: section.max_class.0,
        remote_memory: section.remote_memory.clone(),
        rootfs: section.rootfs.clone(),
        virt: section.virt.0,
        replica_period_secs: section.replica_period_secs,
        data_disk_gib_max: section.data_disk_gib_max,
        disk_version_keep_last_count: section.disk_version_keep_last_count,
        durable_disk_version_gib_max: section.durable_disk_version_gib_max,
        durable_disk_version_max: section.durable_disk_version_max,
        config_revision: section.config_revision,
        updated_at: i64::try_from(now_ms).unwrap_or(i64::MAX),
    }
}

/// A tenant's fairness terms: its weight and limits, no guaranteed share, the whole cell at most.
pub fn terms_of(section: &TenantSection) -> Result<TenantTerms> {
    let refused = |e: agentrun_scheduling::SchedulingError| {
        ApiError::config(format!("tenant {}: {e}", section.name))
    };
    TenantTerms {
        weight: Weight::new(section.scheduling_weight).map_err(refused)?,
        max_queued_operations: section.max_queued_operations,
        max_admitted_operations: section.max_admitted_operations,
        max_running_sandboxes: section.max_running_sandboxes,
        guaranteed_share: None,
        max_share: Share::WHOLE,
    }
    .validate()
    .map_err(refused)
}

/// The policies a configuration states for its registered tenants.
fn wanted_of(
    config: &ServerConfig,
    ids: &BTreeMap<String, TenantId>,
) -> BTreeMap<TenantId, Wanted> {
    config
        .tenants
        .iter()
        .filter_map(|section| {
            let tenant = *ids.get(&section.name)?;
            let wanted = Wanted {
                name: section.name.clone(),
                policy: policy_of(section, tenant, 0),
            };
            Some((tenant, wanted))
        })
        .collect()
}

/// Each registered tenant's fairness terms, checked.
fn all_terms(
    config: &ServerConfig,
    ids: &BTreeMap<String, TenantId>,
) -> Result<Vec<(TenantId, TenantTerms)>> {
    config
        .tenants
        .iter()
        .filter_map(|section| Some((*ids.get(&section.name)?, section)))
        .map(|(tenant, section)| Ok((tenant, terms_of(section)?)))
        .collect()
}

/// Registers the tenants `names`, [`AT_ONCE`] at a time.
async fn register_all(
    store: &Arc<StoreClient>,
    names: Vec<String>,
) -> Vec<(String, Result<TenantId>)> {
    each(names, AT_ONCE, |name| {
        let store = Arc::clone(store);
        async move {
            let id = store.register_tenant(&name).await.and_then(|record| {
                TenantId::parse(&record.tenant_id)
                    .map_err(|e| ApiError::config(format!("the store drew a bad tenant ID: {e}")))
            });
            (name, id)
        }
    })
    .await
}

/// What a replica runs from: one configuration, its secrets, and the IDs of its tenants.
struct Installed {
    config: ServerConfig,
    secrets: Secrets,
    ids: BTreeMap<String, TenantId>,
    /// How many configurations were installed before this one: a call to the store that began
    /// under another one is not applied.
    generation: u64,
}

/// What the boot snapshot file was last written from.
#[derive(Clone, Debug, PartialEq, Eq)]
struct KeptFrom {
    policies: FeedMark,
    nodes: u64,
    tenants: usize,
    tools: u64,
    ceilings: u64,
}

/// The running replica.
pub struct ApiServer {
    installed: Mutex<Installed>,
    secrets: Arc<dyn SecretSource>,
    clock: Arc<dyn Clock>,
    kept_from: Mutex<Option<KeptFrom>>,
    /// The generation of the template catalog its file holds.
    kept_templates_at: Mutex<Option<FeedMark>>,
    push: Arc<PolicyPush>,
    quota: Arc<QuotaGate>,
    reloading: tokio::sync::Mutex<()>,
    state: State,
    auth: Arc<Auth>,
    derived: Arc<Derived>,
    facts: Arc<FactPlane>,
    catalog: Arc<Catalog>,
    tools: Arc<ToolsCatalog>,
    facade: Option<(PathPrefix, FacadeConfig)>,
    /// The strays that takes of warm stock left.
    strays: Arc<StrayReaper>,
    tickets: Arc<TicketIssue>,
    /// The replica's ID.
    replica: String,
    replicas: Arc<ReplicaCount>,
}

impl std::fmt::Debug for ApiServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiServer").finish_non_exhaustive()
    }
}

/// How long after a refusal a boot with no boot snapshot asks the store again.
const BOOT_ASKS_AGAIN: Duration = Duration::from_millis(500);

/// How often a replica that stops looks whether its requests left anything.
const SETTLE_LOOK: Duration = Duration::from_millis(50);

fn now_ms(clock: &dyn Clock) -> u64 {
    clock.unix_ms()
}

impl ApiServer {
    /// Boots a replica of `config` over `parts`.
    pub async fn boot(config: ServerConfig, parts: Parts) -> Result<Arc<Self>> {
        config.check()?;
        let replica = config.replica_id();
        // First: what cannot be written down does not start.
        let audit = match &config.audit.file {
            Some(file) => {
                let proxies = config.trusted_proxies()?;
                let clock = Arc::clone(&parts.clock);
                let audit = Audit::open(file, replica.clone(), proxies, clock)?;
                Some(Arc::new(audit))
            }
            None => None,
        };
        let secrets = read_secrets(&config, parts.secrets.as_ref())?;
        let store = Arc::new(StoreClient::new(
            Arc::clone(&parts.transport),
            config.store.url.clone(),
            Arc::clone(&secrets.store_token),
        ));
        let policies = Arc::new(PolicyHolder::new());
        let push = Arc::new(PolicyPush::new(
            Arc::clone(&store),
            Arc::clone(&policies),
            Arc::clone(&parts.clock),
        ));
        let until = tokio::time::Instant::now()
            + Duration::from_millis(config.api_server.boot_store_deadline_ms);
        let mut refused = false;
        let (snapshot, from_store) = loop {
            let answers = tokio::time::timeout_at(
                until,
                Self::ask_store(&config, &store, parts.clock.as_ref()),
            )
            .await;
            let away = match answers {
                Ok(Ok(snapshot)) => {
                    policies.install(snapshot.policies.clone());
                    break (snapshot, true);
                }
                Ok(Err(error)) => {
                    // Asked again and again, it says so once.
                    if !std::mem::replace(&mut refused, true) {
                        tracing::warn!(error = ?error, "the store refused the boot");
                    }
                    !error.is_final()
                }
                Err(_) => {
                    tracing::warn!("the store did not answer the boot in time");
                    false
                }
            };
            match Self::kept_snapshot(&config, &policies, now_ms(parts.clock.as_ref())) {
                Ok(kept) => break (kept, false),
                // In a cell that starts, the store is up in a moment.
                Err(_) if away && tokio::time::Instant::now() + BOOT_ASKS_AGAIN < until => {
                    tokio::time::sleep(BOOT_ASKS_AGAIN).await;
                }
                Err(error) => return Err(error),
            }
        };
        let tools = Arc::new(ToolsCatalog::new());
        if let Some(releases) = &snapshot.tools {
            tools.install(releases);
        }
        let ids: BTreeMap<String, TenantId> = snapshot
            .tenants
            .iter()
            .filter_map(|t| {
                TenantId::parse(&t.tenant_id)
                    .ok()
                    .map(|id| (t.name.clone(), id))
            })
            .filter(|(name, _)| config.tenants.iter().any(|t| t.name == *name))
            .collect();
        push.want(wanted_of(&config, &ids));
        if from_store {
            // What the store does not take in the time that is left follows in the background.
            match tokio::time::timeout_at(until, push.round()).await {
                Ok(Ok(0)) => {}
                Ok(Ok(left)) => tracing::warn!(left, "policies wait for the store"),
                Ok(Err(error)) => tracing::warn!(error = ?error, "the policies wait for the store"),
                Err(_) => tracing::warn!("the store did not take the policies in time"),
            }
        }
        let (tables, admissions) = tables(&config, &secrets, &ids)?;
        let rate =
            TenantRate::new(Arc::clone(&parts.clock)).with_open_max(config.api.max_in_flight);
        let rate = Arc::new(rate);
        rate.install(config.placement.replicas, rate_limits(&config, &ids));
        let auth = Auth::new(tables, Arc::clone(&policies), Arc::clone(&rate))
            .with_platform_certificates(config.platform_certificates()?);
        let auth = Arc::new(auth);
        let admissions = Arc::new(admissions);
        let nodes = Arc::clone(&parts.nodes);
        nodes.set_admissions(Arc::clone(&admissions));
        nodes.install(snapshot.nodes, snapshot.nodes_read);
        let registry = Arc::new(NodeRegistry::new(
            Arc::clone(&nodes),
            Arc::clone(&store),
            Arc::clone(&parts.clock),
            Duration::from_millis(config.placement.clock_skew_allowance_ms),
        ));
        let client = Arc::new(NodeClient::new(Arc::clone(&parts.transport), admissions));
        let derived_config = DerivedConfig {
            key_prefix: config
                .redis
                .as_ref()
                .map_or_else(|| "agentrun".to_owned(), |r| r.key_prefix.clone()),
            deadline_ms: config.redis.as_ref().map_or(50, |r| r.deadline_ms),
            directory_ttl_secs: config
                .redis
                .as_ref()
                .map_or(3_600, |r| r.directory_ttl_secs),
            directory_batch_max: config.api_server.directory_batch_max,
            directory_pending_max: config.api_server.directory_pending_max,
        };
        let backend = Arc::new(parts.derived);
        let derived_error = |source| ApiError::Derived {
            source,
            location: snafu::location!(),
        };
        let quota = Arc::new(QuotaGate::new(
            QuotaCounter::new(Arc::clone(&backend), derived_config.clone())
                .map_err(derived_error)?,
            Arc::clone(&parts.clock),
        ));
        let derived = Arc::new(Derived::new(backend, derived_config).map_err(derived_error)?);
        let owner = Arc::new(OwnerResolution::new(
            registry,
            Arc::clone(&client),
            Arc::clone(&store),
            Arc::clone(&derived),
            Arc::clone(&parts.clock),
            Duration::from_millis(config.api_server.tag_question_timeout_ms),
        ));
        let facts = Arc::new(FactPlane::new(
            parts.facts,
            &replica,
            Arc::clone(&nodes),
            Arc::clone(&client),
            Arc::clone(&store),
            Arc::clone(&derived),
            Arc::clone(&parts.clock),
        ));
        let stock_ends = StockCharges::new(Arc::clone(&quota), Arc::clone(&policies));
        let placer = (parts.placer)(&nodes, &client, Arc::new(stock_ends))?;
        let strays = Arc::new(StrayReaper::new(Arc::clone(&nodes), Arc::clone(&client))?);
        placer.set_terms(&all_terms(&config, &ids)?)?;
        let tickets = Arc::new(
            TicketIssue::new(
                &config.ticket.signing_key_id,
                &secrets.ticket_seed,
                config.api_server.ticket_ttl_secs,
                &config.api_server.ingress_endpoint,
                Arc::clone(&parts.clock),
            )?
            .with_browser_domain(config.api_server.browser_domain.as_deref())
            .with_port_tickets(config.ticket.port_tickets),
        );
        check_listed(&tickets.issuer_key(), config.ticket.verifiers()?.as_ref())?;
        let catalog = Arc::new(Catalog::new(Arc::clone(&store), Arc::clone(&parts.clock)));
        if !from_store {
            Self::kept_templates(&config, &catalog);
            if let Some(view) = policies.view() {
                catalog.policies().restore(&view, &snapshot.ceilings);
            }
        }
        let settings = create_settings(&config)?;
        crate::metrics::REPLICA_METRICS
            .create_defaults_fingerprint
            .set(settings.fingerprint());
        tracing::info!(
            fingerprint = settings.fingerprint(),
            network = %serde_json::json!(settings.default_network),
            vcpus = settings.default_vcpus,
            mem_mib = settings.default_mem_mib,
            ttl_secs = settings.default_ttl_secs,
            "what a create gets where it names nothing"
        );
        let create = Arc::new(
            CreateBoundary::new(
                settings,
                Arc::clone(&placer),
                Arc::clone(&quota),
                Arc::clone(&catalog),
                Arc::clone(&nodes),
                Arc::clone(&owner),
                Arc::clone(&tickets),
                Arc::clone(&parts.clock),
            )?
            .with_auth(Arc::clone(&auth))
            .with_warm(crate::create::warm::WarmParts {
                policies: Arc::clone(&policies),
                client: Arc::clone(&client),
                refills: Arc::default(),
                builds: Arc::default(),
                strays: Arc::clone(&strays) as Arc<_>,
            }),
        );
        let service = Arc::new(
            ApiService::new(
                Arc::clone(&owner),
                Arc::clone(&nodes),
                Arc::clone(&client),
                Arc::clone(&store),
                create,
                Arc::clone(&quota),
                Arc::clone(&tickets),
                Arc::clone(&parts.clock),
                Lister::new(
                    Arc::clone(&nodes),
                    Arc::clone(&client),
                    Arc::clone(&store),
                    Arc::clone(&facts),
                    ListSettings {
                        concurrency: config.api_server.list_concurrency,
                        deadline: Duration::from_millis(config.api_server.list_deadline_ms),
                        lost_after: Duration::from_secs(config.api_server.lost_declare_after_secs),
                    },
                ),
            )
            .with_migration(match &config.migration {
                Some(section) => section.settings()?,
                None => None,
            })
            .with_archive(config.api_server.archive())
            .with_toolkit_seal(secrets.toolkit_seal.clone())
            .with_policies(Arc::clone(&policies)),
        );
        let events_store = Arc::clone(&store);
        let state = Arc::new(Shared {
            resources: Arc::new(
                Resources::new(
                    Arc::clone(&store),
                    Arc::clone(&policies),
                    Arc::clone(&catalog),
                )
                .with_proofs(ObjectProofs::new(
                    Arc::clone(&nodes),
                    Arc::clone(&client),
                    Arc::clone(&parts.clock),
                ))
                .with_releases(SnapshotReleases::new(
                    Arc::clone(&nodes),
                    Arc::clone(&client),
                )),
            ),
            service,
            auth: Arc::clone(&auth),
            nodes,
            facts: Arc::clone(&facts),
            client,
            store,
            placer,
            stopping: CancellationToken::new(),
            events: Arc::new(OperationWatch::new(
                events_store,
                Arc::clone(catalog.names()),
                StreamBounds {
                    tenant: config.api_server.event_streams_per_tenant,
                    replica: config.api_server.event_streams_max,
                },
            )),
            bodies: Arc::new(BodyMemory::new(config.api.body_memory_mib << 20)),
            registry: parts.registry,
            audit,
            node_addresses: config.node_addresses()?,
            placement_max_staleness_secs: PLACEMENT_MAX_STALENESS_SECS,
        });
        let facade = match &config.e2b {
            Some(e2b) => {
                let prefix = PathPrefix::parse(&e2b.path_prefix)
                    .map_err(|e| ApiError::config(e.to_string()))?;
                let domain = match &e2b.sdk_domain {
                    Some(domain) => domain.clone(),
                    None => host_of(&config.api_server.ingress_endpoint),
                };
                let domain =
                    SdkDomain::parse(&domain).map_err(|e| ApiError::config(e.to_string()))?;
                Some((prefix, FacadeConfig::new(domain)))
            }
            None => None,
        };
        let replicas = Arc::new(ReplicaCount::new(config.placement.replicas));
        let server = Arc::new(ApiServer {
            tickets,
            replica,
            replicas,
            installed: Mutex::new(Installed {
                config,
                secrets,
                ids,
                generation: 0,
            }),
            secrets: parts.secrets,
            clock: parts.clock,
            kept_from: Mutex::new(None),
            kept_templates_at: Mutex::new(None),
            push,
            quota,
            reloading: tokio::sync::Mutex::new(()),
            state,
            auth,
            derived,
            facts,
            catalog,
            tools,
            facade,
            strays,
        });
        if from_store && let Err(error) = server.keep_boot_snapshot().await {
            tracing::warn!(error = ?error, "the boot snapshot was not written");
        }
        Ok(server)
    }

    /// The boot snapshot a replica starts from while the store is away, its policies installed.
    fn kept_snapshot(
        config: &ServerConfig,
        policies: &PolicyHolder,
        now_ms: u64,
    ) -> Result<BootSnapshot> {
        let section = &config.api_server;
        let kept: KeptSnapshot =
            BootSnapshot::read(&section.boot_snapshot_file)?.ok_or_else(|| {
                ApiError::config("the store did not answer and there is no boot snapshot")
            })?;
        let age = kept.age(now_ms);
        API_EVENTS.record(ApiEvent::BootFromSnapshot);
        tracing::warn!(
            age_secs = age.as_secs(),
            policy_revision = kept.snapshot.policies.revision,
            node_revision = kept.snapshot.nodes.revision,
            "the replica boots from its boot snapshot"
        );
        policies.install(kept.snapshot.policies.clone());
        policies.vouched_ago(age);
        if age > Duration::from_secs(section.boot_snapshot_max_age_secs) {
            policies.expire();
            tracing::error!(
                age_secs = age.as_secs(),
                limit_secs = section.boot_snapshot_max_age_secs,
                "the boot snapshot is too old to create a sandbox or sign a ticket by: the \
                 replica answers reads and kills until the store answers"
            );
        }
        Ok(kept.snapshot)
    }

    /// Puts the template catalog of the replica's file in, so that a create finds its template
    /// while the store is away. A replica starts without it as well: those creates are refused
    /// until the store answers.
    fn kept_templates(config: &ServerConfig, catalog: &Catalog) {
        let path = templates_file(&config.api_server.boot_snapshot_file);
        match catalog.names().restore(&path) {
            Ok(Some(generation)) => tracing::warn!(
                %generation,
                "the replica starts with the template catalog of its file"
            ),
            Ok(None) => tracing::warn!("no template catalog was kept: creates wait for the store"),
            Err(error) => tracing::error!(
                error = ?error,
                "the kept template catalog is not used: creates wait for the store"
            ),
        }
    }

    /// Reads what a replica starts from, and registers every configured tenant.
    async fn ask_store(
        config: &ServerConfig,
        store: &Arc<StoreClient>,
        clock: &dyn Clock,
    ) -> Result<BootSnapshot> {
        let nodes_read = ReadStart::now(clock);
        let (policies, nodes, tools) = tokio::join!(
            store.policy_snapshot(None),
            store.nodes_snapshot(),
            ToolsCatalog::read(store),
        );
        let policies =
            policies?.ok_or_else(|| ApiError::config("the store answered no policy snapshot"))?;
        let nodes = nodes?;
        let names = config.tenants.iter().map(|t| t.name.clone()).collect();
        let mut tenants = Vec::with_capacity(config.tenants.len());
        for (name, registered) in register_all(store, names).await {
            match registered {
                Ok(tenant) => tenants.push(internal::TenantRecord {
                    tenant_id: tenant.to_string(),
                    name,
                    created_at: 0,
                }),
                // The file may know the tenant's ID.
                Err(error) if error.is_unreachable() => return Err(error),
                Err(error) => {
                    tracing::error!(tenant = %name, error = %error, "the tenant is not registered and waits");
                }
            }
        }
        if let Err(error) = &tools {
            tracing::info!(error = %error, "the tools catalog waits for the store");
        }
        Ok(BootSnapshot {
            tenants,
            policies,
            nodes,
            nodes_read,
            tools: tools.ok(),
            // The catalog reads them, tenant by tenant.
            ceilings: Vec::new(),
        })
    }

    /// The shared state of the routes.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The registered tenants, by name.
    pub fn tenants(&self) -> BTreeMap<String, TenantId> {
        self.installed.lock().ids.clone()
    }

    /// The replica stops: `/readyz` says so from here on, and every other request is served as
    /// before.
    pub fn stops(&self) {
        self.state.stopping.cancel();
    }

    /// Waits, for `most`, until what this replica sent for requests that are gone can leave no
    /// sandbox that nobody has: each attempt's end is known and each stray is killed. Whether that
    /// came in time; what is left lives until its TTL.
    pub async fn settles(&self, most: Duration) -> bool {
        let settled = async {
            let waiting = || {
                let creates = self.state.placer.unsettled() + self.strays.waiting();
                creates + self.state.service.resumes_under_way()
            };
            while waiting() > 0 {
                tokio::time::sleep(SETTLE_LOOK).await;
            }
        };
        tokio::time::timeout(most, settled).await.is_ok()
    }

    /// Writes what the audit file still has to hold, and closes it. The last step of a stop.
    pub fn close_audit(&self) {
        if let Some(audit) = &self.state.audit {
            audit.stop();
        }
    }

    /// The whole router: every route, the request edge, and the facade under its prefix.
    pub fn router(&self) -> Router {
        self.router_of(Served::All)
    }

    /// The router of a listener that serves `served`. The facade goes with the public API.
    pub fn router_of(&self, served: Served) -> Router {
        let mut router = crate::routes::router(Arc::clone(&self.state), served);
        let facade = self.facade.as_ref().filter(|_| served != Served::Internal);
        if let Some((prefix, config)) = facade {
            let backend = Arc::new(FacadeService::new(
                Arc::clone(&self.state.service),
                Arc::clone(&self.auth),
                Arc::clone(&self.catalog),
                Arc::clone(&self.tools),
                Arc::clone(&self.clock),
            ));
            let facade = crate::requests::Facade {
                prefix: prefix.as_str().into(),
                auth: Arc::clone(&self.auth),
                audit: self.state.audit.clone(),
            };
            let tell = move |request, next| crate::requests::facade(facade.clone(), request, next);
            router = router.nest(
                prefix.as_str(),
                agentrun_cp_e2b::router(backend, config.clone())
                    .layer(axum::middleware::from_fn(tell)),
            );
        }
        router.layer(agentrun_telemetry::RequestLayer::new(
            &API_REQUESTS,
            &API_EVENTS,
        ))
    }

    /// Polls the policy snapshot with the held revision. Whether a newer one was installed.
    pub async fn refresh_policies(&self) -> Result<bool> {
        self.push.refresh().await
    }

    /// Sends the store each policy it has not taken yet, once; how many are left.
    pub async fn push_policies(&self) -> Result<usize> {
        self.push.round().await
    }

    /// Reads the tools releases.
    pub async fn refresh_tools(&self) -> Result<()> {
        self.tools.refresh(&self.state.store).await
    }

    /// Registers each configured tenant that waits for the store and installs its credentials;
    /// how many still wait. A reload meanwhile goes first, and its own tenants are asked for at
    /// the next call.
    pub async fn register_waiting(&self) -> usize {
        let (generation, waiting) = {
            let installed = self.installed.lock();
            let waiting: Vec<String> = installed
                .config
                .tenants
                .iter()
                .filter(|t| !installed.ids.contains_key(&t.name))
                .map(|t| t.name.clone())
                .collect();
            (installed.generation, waiting)
        };
        if waiting.is_empty() {
            return 0;
        }
        let mut left = 0;
        let mut found = Vec::new();
        for (name, registered) in register_all(&self.state.store, waiting).await {
            match registered {
                Ok(tenant) => found.push((name, tenant)),
                Err(error) => {
                    tracing::info!(tenant = %name, error = %error, "a tenant waits for the store");
                    left += 1;
                }
            }
        }
        if found.is_empty() {
            return left;
        }
        let _guard = self.reloading.lock().await;
        let (config, secrets, mut ids) = {
            let installed = self.installed.lock();
            if installed.generation != generation {
                return left + found.len();
            }
            (
                installed.config.clone(),
                installed.secrets.clone(),
                installed.ids.clone(),
            )
        };
        let registered = found.len();
        ids.extend(found);
        match self.install(config, secrets, ids) {
            Ok(()) => tracing::info!(
                registered,
                waiting = left,
                "tenants that waited for the store are registered"
            ),
            Err(error) => {
                tracing::warn!(error = ?error, "the tables of newly registered tenants were refused");
            }
        }
        left
    }

    /// Installs a configuration whole, or refuses it with nothing changed. It asks nobody.
    fn install(
        &self,
        config: ServerConfig,
        secrets: Secrets,
        ids: BTreeMap<String, TenantId>,
    ) -> Result<()> {
        let (tables, admissions) = tables(&config, &secrets, &ids)?;
        let issuer = self
            .tickets
            .another(&config.ticket.signing_key_id, &secrets.ticket_seed)?;
        check_listed(&issuer.issuer_key(), config.ticket.verifiers()?.as_ref())?;
        self.state.placer.set_terms(&all_terms(&config, &ids)?)?;
        // Nothing below this line can fail.
        self.tickets.install(issuer);
        self.replicas.configure(config.placement.replicas);
        self.auth
            .rate()
            .install(self.replicas.now(), rate_limits(&config, &ids));
        self.auth.install(tables);
        // The client first: a node the table names is then one it has a token for.
        let admissions = Arc::new(admissions);
        self.state.client.set_admissions(Arc::clone(&admissions));
        self.state.nodes.set_admissions(admissions);
        self.state.store.set_token(Arc::clone(&secrets.store_token));
        self.state
            .service
            .set_toolkit_seal(secrets.toolkit_seal.clone());
        self.push.want(wanted_of(&config, &ids));
        let mut installed = self.installed.lock();
        let generation = installed.generation + 1;
        *installed = Installed {
            config,
            secrets,
            ids,
            generation,
        };
        Ok(())
    }

    /// Reads the node registry and installs it.
    pub async fn refresh_nodes(&self) -> Result<()> {
        self.state
            .service
            .owner()
            .registry()
            .refresh()
            .await
            .map_err(|why| ApiError::Unreachable {
                peer: crate::Peer::Store,
                sent: true,
                reason: why,
                location: snafu::location!(),
            })
    }

    /// Writes the boot snapshot from what the replica holds now, where that changed since the
    /// last write.
    pub async fn keep_boot_snapshot(&self) -> Result<()> {
        let Some(policies) = self.auth.policies().view() else {
            return Ok(());
        };
        let tenants: Vec<internal::TenantRecord> = self
            .installed
            .lock()
            .ids
            .iter()
            .map(|(name, id)| internal::TenantRecord {
                tenant_id: id.to_string(),
                name: name.clone(),
                created_at: 0,
            })
            .collect();
        // Counted before the read: a change between the two is written at the next call.
        let changes = self.state.nodes.changes();
        let Some((nodes, nodes_read)) = self.state.nodes.registry() else {
            return Ok(());
        };
        let (ceilings, known) = self.catalog.policies().ceilings();
        let snapshot = BootSnapshot {
            tenants,
            policies: policies.snapshot().clone(),
            nodes,
            nodes_read,
            tools: self.tools.releases(),
            ceilings,
        };
        self.write_boot_snapshot(&snapshot, changes, known)
    }

    /// Writes the template catalog beside the boot snapshot, where it changed since the last write.
    pub async fn keep_templates(&self) -> Result<()> {
        let path = templates_file(&self.installed.lock().config.api_server.boot_snapshot_file);
        let names = Arc::clone(self.catalog.names());
        let written = self.kept_templates_at.lock().clone();
        // Hundreds of megabytes at the most: off the tasks that serve.
        let kept = tokio::task::spawn_blocking(move || names.keep(&path, written))
            .await
            .map_err(|error| {
                ApiError::refused(
                    PublicCode::Internal,
                    format!("the write of the template catalog ended: {error}"),
                )
            })??;
        *self.kept_templates_at.lock() = kept;
        Ok(())
    }

    /// Writes `snapshot`, whose nodes are those of the table at its change `nodes`, and whose
    /// ceilings those of the catalog at its change `ceilings`.
    fn write_boot_snapshot(
        &self,
        snapshot: &BootSnapshot,
        nodes: u64,
        ceilings: u64,
    ) -> Result<()> {
        let from = KeptFrom {
            policies: FeedMark::new(snapshot.policies.epoch.clone(), snapshot.policies.revision),
            nodes,
            tenants: snapshot.tenants.len(),
            tools: self.tools.changes(),
            ceilings,
        };
        let path = {
            let installed = self.installed.lock();
            installed.config.api_server.boot_snapshot_file.clone()
        };
        if self.kept_from.lock().as_ref() == Some(&from) {
            return Ok(());
        }
        snapshot.write(&path, &self.replica, now_ms(self.clock.as_ref()))?;
        *self.kept_from.lock() = Some(from);
        Ok(())
    }

    /// Reloads `config`: all of it or none of it.
    pub async fn reload(&self, config: ServerConfig) -> Result<()> {
        let began = std::time::Instant::now();
        let changed = {
            let installed = self.installed.lock();
            config.changed_from(&installed.config)
        };
        let result = self.reload_inner(config).await;
        if let Some(audit) = &self.state.audit {
            let refused = result.as_ref().err();
            let code = refused.map(|error| error.public_answer(OperationKind::Other).code);
            audit.reload(changed, code, began.elapsed());
        }
        if let Err(error) = &result {
            API_EVENTS.record(ApiEvent::ReloadRefused);
            tracing::warn!(error = ?error, "the reload is refused; the running tables stay");
        }
        result
    }

    /// Reloads the file at `path` at each `hangup`, one reload after another. The file is read when
    /// its turn comes: signals that came during a reload ask for one more, of the file as it is
    /// then.
    pub async fn reload_at(self: Arc<Self>, mut hangup: Signal, path: PathBuf) {
        while hangup.recv().await.is_some() {
            match ServerConfig::load(&path) {
                Ok(config) => {
                    if self.reload(config).await.is_ok() {
                        tracing::info!("reloaded");
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "the reload's configuration is refused");
                }
            }
        }
    }

    async fn reload_inner(&self, config: ServerConfig) -> Result<()> {
        let started = std::time::Instant::now();
        let guard = self.reloading.lock().await;
        config.check()?;
        let (running, mut ids) = {
            let installed = self.installed.lock();
            (installed.config.clone(), installed.ids.clone())
        };
        config.reloadable_from(&running)?;
        let secrets = read_secrets(&config, self.secrets.as_ref())?;
        if let Some(view) = self.auth.policies().view() {
            for (tenant, wanted) in wanted_of(&config, &ids) {
                if let Some(why) = view
                    .get(tenant)
                    .and_then(|held| goes_back(held, &wanted.policy))
                {
                    return Err(ApiError::config(format!("tenant {}: {why}", wanted.name)));
                }
            }
        }
        let added: Vec<String> = config
            .tenants
            .iter()
            .filter(|t| !running.tenants.iter().any(|held| held.name == t.name))
            .map(|t| t.name.clone())
            .collect();
        if !added.is_empty() {
            let limit = Duration::from_millis(config.api_server.boot_store_deadline_ms);
            let registered =
                tokio::time::timeout(limit, register_all(&self.state.store, added.clone()))
                    .await
                    .map_err(|_| {
                        ApiError::config(format!(
                            "the store did not register the added tenants {} in time",
                            added.join(", ")
                        ))
                    })?;
            for (name, tenant) in registered {
                ids.insert(name, tenant?);
            }
        }
        self.install(config, secrets, ids)?;
        drop(guard);
        tracing::info!(
            took_ms = started.elapsed().as_millis() as u64,
            added = added.len(),
            "the reload is installed"
        );
        if let Err(error) = self.refresh_nodes().await {
            tracing::info!(error = ?error, "the node table waits for the store after a reload");
        }
        Ok(())
    }

    /// Starts the replica's tasks. The policy refresh, the node registry watch and the directory
    /// writer are vital: the replica is of no use once one of them has ended.
    pub fn spawn_tasks(self: &Arc<Self>) -> Tasks {
        let mut tasks = Tasks::new();
        let this = Arc::clone(self);
        tasks.vital("policy refresh", async move {
            let mut tick = tokio::time::interval(POLICY_REFRESH);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if let Err(error) = this.refresh_policies().await {
                    tracing::info!(error = %error, "the policy snapshot was not refreshed");
                }
                // A scrape states the age itself; a file of the metrics reads this one.
                this.auth.policies().note_age();
            }
        });
        let this = Arc::clone(self);
        tasks.vital("node registry watch", async move {
            let registry = Arc::clone(this.state.service.owner().registry());
            let mut pause = NODES_REFRESH;
            let mut said: Option<tokio::time::Instant> = None;
            loop {
                match registry.refresh().await {
                    Ok(()) => {
                        if said.take().is_some() {
                            tracing::info!("the node registry is read again");
                        }
                        pause = NODES_REFRESH;
                    }
                    Err(error) => {
                        if said.is_none_or(|at| at.elapsed() >= NODES_WARN_EVERY) {
                            tracing::warn!(
                                error,
                                "the node registry was not read: the replica keeps its table"
                            );
                            said = Some(tokio::time::Instant::now());
                        }
                        pause = (pause * 2).min(NODES_REFRESH_MAX);
                    }
                }
                if let Some(age) = registry.age() {
                    crate::metrics::REPLICA_METRICS
                        .node_table_age_seconds
                        .set_duration(age);
                }
                tokio::time::sleep(pause).await;
            }
        });
        let ended = self.state.placer.task_ended();
        tasks.vital("placement step", async move {
            let task = ended.await;
            tracing::error!(task, "the placement step cannot go on");
        });
        let writer = Arc::clone(self.derived.writer());
        tasks.finishing("directory writer", move |stopping| {
            writer.run(async move { stopping.cancelled().await })
        });
        let facts = Arc::clone(&self.facts);
        tasks.restarted("fact streams", move || Arc::clone(&facts).supervise());
        let facts = Arc::clone(&self.facts);
        tasks.restarted("roster claims", move || Arc::clone(&facts).check_claims());
        let facts = Arc::clone(&self.facts);
        tasks.restarted("obsolete runs", move || {
            Arc::clone(&facts).end_obsolete_runs()
        });
        let facts = Arc::clone(&self.facts);
        // An entry of the shared directory is renewed three times in its life.
        let every = Duration::from_secs(self.derived.config().directory_ttl_secs) / 3;
        tasks.restarted("directory keeper", move || {
            Arc::clone(&facts).keep_directory(every)
        });
        let events = Arc::clone(&self.state.events);
        tasks.restarted("operation watch", move || Arc::clone(&events).run());
        let this = Arc::clone(self);
        tasks.restarted("replica count", move || {
            let this = Arc::clone(&this);
            async move {
                let (derived, stopping) = (&this.derived, &this.state.stopping);
                this.replicas
                    .follow(&this.replica, derived, this.auth.rate(), stopping)
                    .await
            }
        });
        let push = Arc::clone(&self.push);
        tasks.restarted("policy push", move || Arc::clone(&push).run());
        let quota = Arc::clone(&self.quota);
        tasks.restarted("quota give-backs", move || {
            let quota = Arc::clone(&quota);
            async move { quota.run().await }
        });
        let this = Arc::clone(self);
        tasks.restarted("tenant registration", move || {
            let this = Arc::clone(&this);
            async move {
                let mut pause = REGISTER_PAUSES.0;
                loop {
                    tokio::time::sleep(pause).await;
                    pause = match this.register_waiting().await {
                        0 => REGISTER_PAUSES.0,
                        _ => (pause * 2).min(REGISTER_PAUSES.1),
                    };
                }
            }
        });
        let this = Arc::clone(self);
        tasks.restarted("tools catalog", move || {
            let this = Arc::clone(&this);
            async move {
                loop {
                    tokio::time::sleep(TOOLS_REFRESH).await;
                    if let Err(error) = this.refresh_tools().await {
                        tracing::debug!(error = %error, "the tools catalog was not refreshed");
                    }
                }
            }
        });
        let this = Arc::clone(self);
        let every = self
            .installed
            .lock()
            .config
            .api_server
            .boot_snapshot_interval_secs;
        tasks.restarted("boot snapshot keeper", move || {
            let this = Arc::clone(&this);
            async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(every)).await;
                    if let Err(error) = this.keep_boot_snapshot().await {
                        tracing::info!(error = %error, "the boot snapshot was not kept");
                    }
                    if let Err(error) = this.keep_templates().await {
                        tracing::info!(error = ?error, "the template catalog was not kept");
                    }
                }
            }
        });
        let catalog = Arc::clone(&self.catalog);
        tasks.restarted("template catalog", move || {
            let catalog = Arc::clone(&catalog);
            async move { catalog.names().follow(catalog.store()).await }
        });
        if self.derived.is_shared() {
            let catalog = Arc::clone(&self.catalog);
            let derived = Arc::clone(&self.derived);
            tasks.restarted("template announcements", move || {
                let (catalog, derived) = (Arc::clone(&catalog), Arc::clone(&derived));
                async move { catalog.names().exchange(&derived).await }
            });
        }
        let creator = Arc::clone(self.state.service.creator());
        tasks.vital("template coverage", async move {
            loop {
                tokio::time::sleep(COVERAGE_REFRESH).await;
                let creator = Arc::clone(&creator);
                // A pass over every name of the cell is no work for a thread that serves requests.
                let counted = tokio::task::spawn_blocking(move || creator.uncovered_templates());
                if let Ok(Some(count)) = counted.await {
                    crate::metrics::REPLICA_METRICS
                        .templates_uncovered
                        .set(i64::try_from(count).unwrap_or(i64::MAX));
                }
            }
        });
        let versions = Arc::clone(self.catalog.policies());
        let policies = Arc::clone(self.auth.policies());
        tasks.restarted("network policy catalog", move || {
            Arc::clone(&versions).follow(Arc::clone(&policies))
        });
        let toolkits = Arc::clone(self.catalog.toolkits());
        tasks.restarted("toolkit catalog", move || Arc::clone(&toolkits).follow());
        tasks
    }
}

/// The file of the template catalog: beside the boot snapshot `path`.
fn templates_file(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".templates");
    path.with_file_name(name)
}

fn rate_limits(
    config: &ServerConfig,
    ids: &BTreeMap<String, TenantId>,
) -> Vec<(TenantId, crate::config::RateLimits)> {
    config
        .tenants
        .iter()
        .filter_map(|t| Some((*ids.get(&t.name)?, t.rate_limits.unwrap_or_default())))
        .collect()
}

fn create_settings(config: &ServerConfig) -> Result<CreateSettings> {
    Ok(CreateSettings {
        wait_ceiling_secs: config.placement.create_wait_timeout_secs,
        margin: ReturnMargin::new(
            config.placement.create_return_margin_ms,
            config.placement.create_return_margin_from_ms,
        )
        .map_err(|e| ApiError::config(e.to_string()))?,
        default_vcpus: config.api_server.default_vcpus,
        default_mem_mib: config.api_server.default_mem_mib,
        default_disk_mib: config.api_server.default_disk_mib,
        default_ttl_secs: config.api_server.default_ttl_secs,
        default_network: config
            .api_server
            .default_network
            .clone()
            .unwrap_or_else(crate::create::default_network),
        resizable_vcpus_max: config.api_server.resizable_vcpus_max,
        classes: config
            .classes
            .iter()
            .map(|(name, class)| (name.clone(), class.limits.clone()))
            .collect(),
        clock_skew_allowance: Duration::from_millis(config.placement.clock_skew_allowance_ms),
    })
}

/// The host of an HTTP origin.
pub fn host_of(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    host.to_owned()
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
