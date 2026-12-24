//! `ApiServer`: one replica, composed from its configuration.
//!
//! **Boot.** Read every secret; within `boot_store_deadline_ms` register each configured tenant
//! with the store, upsert its policy, read the policy snapshot and the node registry back, and write
//! those answers to the boot snapshot file. When the store does not answer in time, read the same
//! answers from the file; a configured tenant the file does not name waits for the store. With no
//! file the replica does not start.
//!
//! **Reload.** On `SIGHUP` the replica reads its configuration and secrets again and installs all
//! of it or none of it: added tenants (registered first), new fairness terms, new credential
//! tables, rate limits, node admissions, the store token and the toolkit seal keys. A reload that changes another
//! setting, removes a tenant, names a secret it cannot read, adds a tenant the store does not
//! register, or carries terms the engine refuses is refused whole and the running tables stay. A
//! tenant that waits for the store never fails a reload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::{DerivedConfig, QuotaCounter};
use agentrun_cp_e2b::{E2bKey, FacadeConfig, KeyEntry, KeyRing, PathPrefix, SdkDomain};
use agentrun_domain::ReturnMargin;
use agentrun_identity::{NodeId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::seal::SealKeys;
use agentrun_metrics::Registry;
use agentrun_scheduling::{Share, TenantTerms, Weight};
use ahash::{AHashMap, AHashSet};
use axum::Router;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::auth::{Auth, Tables};
use crate::catalog::Catalog;
use crate::clock::Clock;
use crate::config::{MigrationSection, ServerConfig, TenantSection};
use crate::create::{CreateBoundary, CreateSettings};
use crate::derived::{AnyBackend, Derived};
use crate::error::{ApiError, Result};
use crate::facade::FacadeService;
use crate::keyring::{Credential, Keyring, Role, tokens_of};
use crate::metrics::{API_EVENTS, API_REQUESTS, ApiEvent};
use crate::nodes::{NodeAdmissions, NodeClient, NodeTable};
use crate::owner::OwnerResolution;
use crate::placement::Placer;
use crate::policy::PolicyHolder;
use crate::quota::QuotaGate;
use crate::rate::TenantRate;
use crate::resources::Resources;
use crate::routes::{Shared, State};
use crate::service::{ApiService, ListSettings};
use crate::store::StoreClient;
use crate::tickets::TicketIssue;
use crate::tools::ToolsCatalog;
use crate::transport::PeerTransport;

/// How often the policy snapshot is polled.
pub const POLICY_REFRESH: Duration = Duration::from_secs(5);

/// How often the node registry is read.
pub const NODES_REFRESH: Duration = Duration::from_secs(1);

/// Placement uses a node's facts for at most this long.
pub const PLACEMENT_MAX_STALENESS_SECS: u64 = 15;

/// The largest body a route reads; the network-policy sync's answer bound.
pub const BODY_LIMIT: usize = 18 << 20;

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

/// Builds the placement step once the node table and the node client exist.
pub type PlacerFactory =
    Box<dyn FnOnce(&Arc<NodeTable>, &Arc<NodeClient>) -> Result<Arc<dyn Placer>> + Send>;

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
    /// The placement step.
    pub placer: PlacerFactory,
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
    tenants: Vec<(Vec<Vec<u8>>, Option<E2bKey>)>,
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

fn read_secrets(config: &ServerConfig, source: &dyn SecretSource) -> Result<Secrets> {
    let store_token = single_token("store.token_file", &source.read(&config.store.token_file)?)?;
    let ticket_seed = utf8(
        "ticket.signing_seed_file",
        source.read(&config.ticket.signing_seed_file)?,
    )?;
    let mut tenants = Vec::with_capacity(config.tenants.len());
    for tenant in &config.tenants {
        let what = format!("tenant {}'s token_file", tenant.name);
        let bearers = tokens_of(&what, &source.read(&tenant.token_file)?)?;
        let e2b = match &tenant.e2b_key_file {
            Some(path) => {
                let text = source.read(path)?;
                Some(E2bKey::parse(text.trim_ascii()).map_err(|e| {
                    ApiError::config(format!("tenant {}'s E2B key: {e}", tenant.name))
                })?)
            }
            None => None,
        };
        tenants.push((bearers, e2b));
    }
    let mut nodes = Vec::with_capacity(config.nodes.len());
    for node in &config.nodes {
        let identity = tokens_of(
            &format!("node {}'s identity token", node.node_id),
            &source.read(&node.identity_token_file)?,
        )?;
        let control = single_token(
            &format!("node {}'s control token", node.node_id),
            &source.read(&node.control_token_file)?,
        )?;
        nodes.push((identity, control));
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
            let tokens = tokens_of(
                &format!("the {} tokens", role.as_str()),
                &source.read(&section.token_file)?,
            )?;
            services.push((role, tokens));
        }
    }
    let (toolkit_seal, toolkit_seal_texts) = match &config.toolkits {
        Some(section) => {
            let what = "toolkits.seal_key_file";
            let text = utf8(what, source.read(&section.seal_key_file)?)?;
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

/// The credential tables and node admissions of a configuration whose registered tenants are
/// `ids`; a tenant without an ID waits for the store.
fn tables(
    config: &ServerConfig,
    secrets: &Secrets,
    ids: &BTreeMap<String, TenantId>,
) -> Result<(Tables, NodeAdmissions)> {
    let mut keyring = Keyring::new();
    let mut revoked = AHashSet::new();
    let mut e2b = Vec::new();
    for (section, (bearers, key)) in config.tenants.iter().zip(&secrets.tenants) {
        let credential = match ids.get(&section.name) {
            Some(tenant) => {
                if section.revoked {
                    revoked.insert(*tenant);
                }
                if let Some(key) = key {
                    e2b.push((
                        key.clone(),
                        KeyEntry {
                            tenant: *tenant,
                            credential_epoch: section.auth_epoch,
                        },
                    ));
                }
                Credential::Tenant {
                    tenant: *tenant,
                    epoch: section.auth_epoch,
                }
            }
            None => Credential::PendingTenant {
                name: section.name.clone(),
            },
        };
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
    for (section, (_, key)) in config.tenants.iter().zip(&secrets.tenants) {
        if let Some(key) = key {
            keyring.forbid(
                key.as_bytes(),
                format!("the E2B key of tenant {}", section.name),
            )?;
        }
    }
    let ring = KeyRing::new(e2b).map_err(|e| ApiError::config(format!("the E2B keys: {e}")))?;
    Ok((
        Tables {
            keyring,
            revoked,
            e2b: Arc::new(ring),
        },
        admissions,
    ))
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
        config_revision: None,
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

/// What a boot snapshot file holds: the store's answers at its last refresh.
#[derive(Clone, Debug, PartialEq)]
pub struct BootSnapshot {
    /// The registered tenants.
    pub tenants: Vec<internal::TenantRecord>,
    /// The policy snapshot.
    pub policies: internal::TenantPolicySnapshot,
    /// The node registry.
    pub nodes: internal::NodeRegistrySnapshot,
}

impl BootSnapshot {
    /// Writes the snapshot to `path` by one rename.
    pub fn write(&self, path: &Path) -> Result<()> {
        let body = json!({
            "tenants": self.tenants,
            "policies": self.policies,
            "nodes": self.nodes,
        });
        let file_error = |error| ApiError::File {
            what: path.display().to_string(),
            error,
            location: snafu::location!(),
        };
        let bytes = serde_json::to_vec(&body).map_err(|error| ApiError::Encode {
            what: "boot snapshot",
            error,
            location: snafu::location!(),
        })?;
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, bytes).map_err(file_error)?;
        std::fs::rename(&temporary, path).map_err(file_error)
    }

    /// How long ago the snapshot at `path` was written; zero where the file system does not say,
    /// or says it is yet to come.
    fn age(path: &Path) -> Duration {
        std::fs::metadata(path)
            .and_then(|file| file.modified())
            .ok()
            .and_then(|written| written.elapsed().ok())
            .unwrap_or_default()
    }

    /// Reads the snapshot at `path`; `None` when there is no file.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(ApiError::File {
                    what: path.display().to_string(),
                    error,
                    location: snafu::location!(),
                });
            }
        };
        let refuse =
            |why: String| ApiError::config(format!("the boot snapshot {}: {why}", path.display()));
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|e| refuse(e.to_string()))?;
        let mut take = |name: &str| value.get_mut(name).map(Value::take).unwrap_or(Value::Null);
        let tenants = match take("tenants") {
            Value::Array(items) => items
                .into_iter()
                .map(agentrun_internal_api::boundary::from_value::<internal::TenantRecord>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| refuse(e.to_string()))?,
            _ => return Err(refuse("no tenants".to_owned())),
        };
        let policies = agentrun_internal_api::boundary::from_value(take("policies"))
            .map_err(|e| refuse(e.to_string()))?;
        let nodes = agentrun_internal_api::boundary::from_value(take("nodes"))
            .map_err(|e| refuse(e.to_string()))?;
        Ok(Some(BootSnapshot {
            tenants,
            policies,
            nodes,
        }))
    }
}

/// The running replica.
pub struct ApiServer {
    config: Mutex<ServerConfig>,
    secrets: Arc<dyn SecretSource>,
    clock: Arc<dyn Clock>,
    ids: Mutex<BTreeMap<String, TenantId>>,
    reloading: tokio::sync::Mutex<()>,
    state: State,
    auth: Arc<Auth>,
    derived: Arc<Derived>,
    catalog: Arc<Catalog>,
    tools: Arc<ToolsCatalog>,
    facade: Option<(PathPrefix, FacadeConfig)>,
}

impl std::fmt::Debug for ApiServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiServer").finish_non_exhaustive()
    }
}

fn now_ms(clock: &dyn Clock) -> u64 {
    clock.unix_ms()
}

impl ApiServer {
    /// Boots a replica of `config` over `parts`.
    pub async fn boot(config: ServerConfig, parts: Parts) -> Result<Arc<Self>> {
        config.check()?;
        let secrets = read_secrets(&config, parts.secrets.as_ref())?;
        let store = Arc::new(StoreClient::new(
            Arc::clone(&parts.transport),
            config.store.url.clone(),
            Arc::clone(&secrets.store_token),
        ));
        let deadline = Duration::from_millis(config.api_server.boot_store_deadline_ms);
        let answers = tokio::time::timeout(
            deadline,
            Self::ask_store(&config, &store, parts.clock.as_ref()),
        )
        .await;
        // How old the boot snapshot file is, where the replica boots from it.
        let mut file_age = None;
        let snapshot = match answers {
            Ok(Ok(snapshot)) => {
                if let Err(error) = snapshot.write(&config.api_server.boot_snapshot_file) {
                    tracing::warn!(error = ?error, "the boot snapshot was not written");
                }
                snapshot
            }
            outcome => {
                match outcome {
                    Ok(Err(error)) => tracing::warn!(error = ?error, "the store refused the boot"),
                    _ => tracing::warn!("the store did not answer the boot in time"),
                }
                let Some(snapshot) = BootSnapshot::read(&config.api_server.boot_snapshot_file)?
                else {
                    return Err(ApiError::config(
                        "the store did not answer and there is no boot snapshot",
                    ));
                };
                file_age = Some(BootSnapshot::age(&config.api_server.boot_snapshot_file));
                API_EVENTS.record(ApiEvent::BootFromSnapshot);
                tracing::warn!("the replica boots from its boot snapshot");
                snapshot
            }
        };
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
        let (tables, admissions) = tables(&config, &secrets, &ids)?;
        let policies = Arc::new(PolicyHolder::new());
        policies.install(snapshot.policies.clone());
        if let Some(ago) = file_age {
            policies.vouched_ago(ago);
        }
        let rate = Arc::new(TenantRate::new(Arc::clone(&parts.clock)));
        rate.install(config.placement.replicas, rate_limits(&config, &ids));
        let auth = Arc::new(Auth::new(tables, Arc::clone(&policies), Arc::clone(&rate)));
        let nodes = Arc::new(NodeTable::new());
        nodes.install(&snapshot.nodes, &admissions);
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
            Arc::clone(&nodes),
            Arc::clone(&client),
            Arc::clone(&store),
            Arc::clone(&derived),
            Duration::from_millis(config.api_server.tag_question_timeout_ms),
        ));
        let placer = (parts.placer)(&nodes, &client)?;
        for section in &config.tenants {
            if let Some(tenant) = ids.get(&section.name) {
                placer.set_terms(*tenant, terms_of(section)?)?;
            }
        }
        let tickets = Arc::new(TicketIssue::new(
            &config.ticket.signing_key_id,
            &secrets.ticket_seed,
            config.api_server.ticket_ttl_secs,
            &config.api_server.ingress_endpoint,
            Arc::clone(&parts.clock),
        )?);
        let catalog = Arc::new(Catalog::new(Arc::clone(&store), Arc::clone(&parts.clock)));
        let tools = Arc::new(ToolsCatalog::new());
        if let Err(error) = tools.refresh(&store).await {
            tracing::info!(error = %error, "the tools catalog waits for the store");
        }
        let create = Arc::new(
            CreateBoundary::new(
                create_settings(&config)?,
                Arc::clone(&placer),
                quota,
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
                strays: Arc::new(crate::placement::StrayReaper::new(
                    Arc::clone(&nodes),
                    Arc::clone(&client),
                )?),
            }),
        );
        let service = Arc::new(
            ApiService::new(
                Arc::clone(&owner),
                Arc::clone(&nodes),
                Arc::clone(&client),
                Arc::clone(&store),
                create,
                tickets,
                Arc::clone(&parts.clock),
                ListSettings {
                    concurrency: config.api_server.list_concurrency,
                    deadline: Duration::from_millis(config.api_server.list_deadline_ms),
                },
            )
            .with_migration(match &config.migration {
                Some(section) => section.settings()?,
                None => None,
            })
            .with_toolkit_seal(secrets.toolkit_seal.clone()),
        );
        let state = Arc::new(Shared {
            resources: Arc::new(
                Resources::new(Arc::clone(&store), Arc::clone(&policies))
                    .with_catalog(Arc::clone(&catalog)),
            ),
            service,
            auth: Arc::clone(&auth),
            nodes,
            client,
            store,
            placer,
            registry: parts.registry,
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
        Ok(Arc::new(ApiServer {
            config: Mutex::new(config),
            secrets: parts.secrets,
            clock: parts.clock,
            ids: Mutex::new(ids),
            reloading: tokio::sync::Mutex::new(()),
            state,
            auth,
            derived,
            catalog,
            tools,
            facade,
        }))
    }

    /// Registers every configured tenant, upserts each policy, and reads the snapshots back.
    async fn ask_store(
        config: &ServerConfig,
        store: &StoreClient,
        clock: &dyn Clock,
    ) -> Result<BootSnapshot> {
        let mut tenants = Vec::with_capacity(config.tenants.len());
        for section in &config.tenants {
            let record = store.register_tenant(&section.name).await?;
            let tenant = TenantId::parse(&record.tenant_id)
                .map_err(|e| ApiError::config(format!("the store drew a bad tenant ID: {e}")))?;
            store
                .put_policy(&policy_of(section, tenant, now_ms(clock)))
                .await?;
            tenants.push(record);
        }
        let policies = store
            .policy_snapshot(None)
            .await?
            .ok_or_else(|| ApiError::config("the store answered no policy snapshot"))?;
        let nodes = store.nodes_snapshot().await?;
        Ok(BootSnapshot {
            tenants,
            policies,
            nodes,
        })
    }

    /// The shared state of the routes.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The registered tenants, by name.
    pub fn tenants(&self) -> BTreeMap<String, TenantId> {
        self.ids.lock().clone()
    }

    /// The whole router: every route, the request edge, and the facade under its prefix.
    pub fn router(&self) -> Router {
        let mut router = crate::routes::router(Arc::clone(&self.state));
        if let Some((prefix, config)) = &self.facade {
            let backend = Arc::new(FacadeService::new(
                Arc::clone(&self.state.service),
                Arc::clone(&self.auth),
                Arc::clone(&self.catalog),
                Arc::clone(&self.tools),
                Arc::clone(&self.clock),
            ));
            router = router.nest(
                prefix.as_str(),
                agentrun_cp_e2b::router(backend, config.clone()),
            );
        }
        router
            .layer(axum::extract::DefaultBodyLimit::max(BODY_LIMIT))
            .layer(agentrun_telemetry::RequestLayer::new(
                &API_REQUESTS,
                &API_EVENTS,
            ))
    }

    /// Polls the policy snapshot with the held revision; registers tenants that wait for the
    /// store. Whether a newer snapshot was installed.
    pub async fn refresh_policies(&self) -> Result<bool> {
        self.register_waiting().await;
        if let Err(error) = self.tools.refresh(&self.state.store).await {
            tracing::debug!(error = %error, "the tools catalog was not refreshed");
        }
        let held = self.auth.policies().revision();
        match self.state.store.policy_snapshot(held).await? {
            Some(snapshot) => Ok(self.auth.policies().install(snapshot)),
            None => {
                self.auth.policies().vouched_ago(Duration::ZERO);
                Ok(false)
            }
        }
    }

    /// Registers each configured tenant that waits for the store, and installs its credentials.
    async fn register_waiting(&self) {
        let _guard = self.reloading.lock().await;
        let config = self.config.lock().clone();
        let waiting: Vec<TenantSection> = {
            let ids = self.ids.lock();
            config
                .tenants
                .iter()
                .filter(|t| !ids.contains_key(&t.name))
                .cloned()
                .collect()
        };
        if waiting.is_empty() {
            return;
        }
        let mut registered = false;
        for section in waiting {
            let Ok(record) = self.state.store.register_tenant(&section.name).await else {
                continue;
            };
            let Ok(tenant) = TenantId::parse(&record.tenant_id) else {
                continue;
            };
            if self
                .state
                .store
                .put_policy(&policy_of(&section, tenant, now_ms(self.clock.as_ref())))
                .await
                .is_err()
            {
                continue;
            }
            if let Ok(terms) = terms_of(&section) {
                let _ = self.state.placer.set_terms(tenant, terms);
            }
            self.ids.lock().insert(section.name.clone(), tenant);
            registered = true;
        }
        if registered && let Err(error) = self.install(&config).await {
            tracing::warn!(error = ?error, "the tables of newly registered tenants were refused");
        }
    }

    /// Reads the secrets of `config` and installs its tables, limits and admissions.
    async fn install(&self, config: &ServerConfig) -> Result<()> {
        let secrets = read_secrets(config, self.secrets.as_ref())?;
        let ids = self.ids.lock().clone();
        let (tables, admissions) = tables(config, &secrets, &ids)?;
        self.auth
            .rate()
            .install(config.placement.replicas, rate_limits(config, &ids));
        self.auth.install(tables);
        self.state.client.set_admissions(admissions);
        self.state.store.set_token(secrets.store_token);
        self.state.service.set_toolkit_seal(secrets.toolkit_seal);
        Ok(())
    }

    /// Reads the node registry and installs it.
    pub async fn refresh_nodes(&self) -> Result<()> {
        self.state
            .service
            .owner()
            .refresh_nodes()
            .await
            .map(|_| ())
            .map_err(|why| ApiError::Unreachable {
                peer: crate::Peer::Store,
                sent: true,
                reason: why,
                location: snafu::location!(),
            })
    }

    /// Writes the boot snapshot from what the replica holds now.
    pub async fn keep_boot_snapshot(&self) -> Result<()> {
        let config = self.config.lock().clone();
        let tenants: Vec<internal::TenantRecord> = self
            .ids
            .lock()
            .iter()
            .map(|(name, id)| internal::TenantRecord {
                tenant_id: id.to_string(),
                name: name.clone(),
                created_at: 0,
            })
            .collect();
        let Some(policies) = self.auth.policies().view() else {
            return Ok(());
        };
        let nodes = self.state.store.nodes_snapshot().await?;
        BootSnapshot {
            tenants,
            policies: policies.snapshot().clone(),
            nodes,
        }
        .write(&config.api_server.boot_snapshot_file)
    }

    /// Reloads `config`: all of it or none of it.
    pub async fn reload(&self, config: ServerConfig) -> Result<()> {
        let result = self.reload_inner(config).await;
        if let Err(error) = &result {
            API_EVENTS.record(ApiEvent::ReloadRefused);
            tracing::warn!(error = ?error, "the reload is refused; the running tables stay");
        }
        result
    }

    async fn reload_inner(&self, config: ServerConfig) -> Result<()> {
        let _guard = self.reloading.lock().await;
        config.check()?;
        let running = self.config.lock().clone();
        config.reloadable_from(&running)?;
        let secrets = read_secrets(&config, self.secrets.as_ref())?;
        let mut ids = self.ids.lock().clone();
        let mut terms = Vec::new();
        for section in &config.tenants {
            let before = running.tenants.iter().find(|t| t.name == section.name);
            if before.is_none() {
                let record = self.state.store.register_tenant(&section.name).await?;
                let tenant = TenantId::parse(&record.tenant_id).map_err(|e| {
                    ApiError::config(format!("the store drew a bad tenant ID: {e}"))
                })?;
                ids.insert(section.name.clone(), tenant);
            }
            if let Some(tenant) = ids.get(&section.name) {
                let changed = before.is_none_or(|b| {
                    (
                        b.scheduling_weight,
                        b.max_queued_operations,
                        b.max_admitted_operations,
                        b.max_running_sandboxes,
                    ) != (
                        section.scheduling_weight,
                        section.max_queued_operations,
                        section.max_admitted_operations,
                        section.max_running_sandboxes,
                    )
                });
                if changed {
                    terms.push((*tenant, terms_of(section)?));
                }
            }
        }
        let (tables, admissions) = tables(&config, &secrets, &ids)?;
        for (tenant, terms) in terms {
            self.state.placer.set_terms(tenant, terms)?;
        }
        for section in &config.tenants {
            if let Some(tenant) = ids.get(&section.name)
                && let Err(error) = self
                    .state
                    .store
                    .put_policy(&policy_of(section, *tenant, now_ms(self.clock.as_ref())))
                    .await
            {
                tracing::warn!(tenant = %section.name, error = ?error, "a policy waits for the store");
            }
        }
        self.auth
            .rate()
            .install(config.placement.replicas, rate_limits(&config, &ids));
        self.auth.install(tables);
        self.state.client.set_admissions(admissions);
        self.state.store.set_token(secrets.store_token);
        self.state.service.set_toolkit_seal(secrets.toolkit_seal);
        *self.ids.lock() = ids;
        *self.config.lock() = config;
        if let Err(error) = self.refresh_nodes().await {
            tracing::info!(error = ?error, "the node table waits for the store after a reload");
        }
        Ok(())
    }

    /// Starts the replica's tasks: the policy refresh, the node registry watch, the directory
    /// writer and the boot snapshot keeper. Dropping a handle does not stop its task.
    pub fn spawn_tasks(self: &Arc<Self>) -> Vec<tokio::task::JoinHandle<()>> {
        let mut tasks = Vec::new();
        let this = Arc::clone(self);
        tasks.push(tokio::spawn(async move {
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
        }));
        let this = Arc::clone(self);
        tasks.push(tokio::spawn(async move {
            let mut tick = tokio::time::interval(NODES_REFRESH);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if let Err(error) = this.refresh_nodes().await {
                    tracing::debug!(error = %error, "the node registry was not read");
                }
            }
        }));
        let writer = Arc::clone(self.derived.writer());
        tasks.push(tokio::spawn(writer.run(std::future::pending::<()>())));
        let this = Arc::clone(self);
        let every = Duration::from_secs(self.config.lock().api_server.boot_snapshot_interval_secs);
        tasks.push(tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            loop {
                tick.tick().await;
                if let Err(error) = this.keep_boot_snapshot().await {
                    tracing::info!(error = %error, "the boot snapshot was not kept");
                }
            }
        }));
        tasks
    }
}

fn rate_limits(
    config: &ServerConfig,
    ids: &BTreeMap<String, TenantId>,
) -> Vec<(TenantId, crate::config::RateLimits)> {
    config
        .tenants
        .iter()
        .filter_map(|t| Some((*ids.get(&t.name)?, t.rate_limits?)))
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
