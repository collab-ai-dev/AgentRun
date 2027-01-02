//! A managed cell of the harness, every process composed in this process from the code its
//! binary runs: the control store over a SQLite file and its HTTP API, API server replicas (the
//! facade mounted) with the placement worker over mutual TLS, the admin worker, and managed
//! nodes that register with the cell. Each listens on a localhost port of its own; certificates
//! come from a CA the cell makes.
//!
//! The store and a replica can be stopped and started again over the same files and ports, as
//! their units would be; Redis is not run: each replica keeps its derived state in memory, or
//! names an address where nothing answers, which is Redis lost.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::placement::{AdmittedTokens, Placer, TableMembership, WorkerPlacer};
use agentrun_cp_api::server::{ApiServer, FileSecrets, Parts};
use agentrun_cp_api::transport::HttpTransport;
use agentrun_cp_derived::{DerivedConfig, NoBackend};
use agentrun_cp_placement::client::TlsDialer;
use agentrun_cp_placement::worker::{
    PlacementWorker, SystemClock as WorkerClock, WorkerConfig, WorkerParts,
};
use agentrun_identity::SchedulerInstanceId;
use agentrun_metrics::Registry;
use agentrun_scheduling::{DomainId, PlacementSettings};
use agentrun_secret_file::{NodeTokens, Token};
use agentrun_tls::{
    ConnectorSettings, HopIdentity, HopListener, IdentityFiles, ListenerSettings, PeerCertificates,
    PooledConnector,
};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use tokio_util::sync::CancellationToken;

use serde_json::json;

use crate::ensure;
use crate::node::{Managed, Node, NodeSetup, free_port, secret, until};
use crate::runner::Outcome;
use crate::steps::Ctx;

static REGISTRY: Registry = Registry::new();

/// The cell's tenant and its bearer.
pub const ACME: &str = "acme";
pub const ACME_TOKEN: &str = "acme-cell-token-0123456789";
pub const GLOBEX_TOKEN: &str = "globex-cell-token-0123456789";
pub const E2B_KEY: &str = "e2b_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const STORE_API_TOKEN: &str = "store-api-server-token-0123456789";
pub(crate) const STORE_ADMIN_TOKEN: &str = "store-admin-worker-token-0123456789";
const STORE_COLLECTOR_TOKEN: &str = "store-collector-token-0123456789";
const STORE_SCRAPER_TOKEN: &str = "store-scraper-token-0123456789";
/// The data-plane service's bearer on the API servers.
pub const DP_TOKEN: &str = "data-plane-service-token-0123456789";
/// The operator's bearer on the API servers.
pub const OPERATOR_TOKEN: &str = "cell-operator-token-0123456789";
/// The warm controller's bearer on the API servers (the admin worker's).
const WARM_TOKEN: &str = "warm-controller-token-0123456789";
/// The migrator's bearer on the API servers (the admin worker's).
pub(crate) const MIGRATOR_TOKEN: &str = "migrator-token-0123456789";
const TICKET_SEED: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

/// Every metric of the cell's own processes, as a scrape writes them.
pub fn scrape() -> String {
    agentrun_metrics::TextEncoder::encode_to_string(&REGISTRY)
}

/// A CA and the identities it issues.
pub struct Pki {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    fn new() -> Result<Pki, String> {
        let mut params = CertificateParams::new(Vec::<String>::new()).ctx("CA params")?;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "cell");
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let key = KeyPair::generate().ctx("CA key")?;
        let certificate = params.self_signed(&key).ctx("CA certificate")?;
        Ok(Pki {
            ca_pem: certificate.pem(),
            issuer: Issuer::new(params, key),
        })
    }

    /// Writes `name`'s certificate, key and the CA under `dir`.
    fn identity(&self, dir: &Path, name: &str) -> Result<IdentityFiles, String> {
        self.identity_of(dir, name, &["localhost"])
    }

    /// As [`Pki::identity`], for the hosts `hosts`.
    fn identity_of(&self, dir: &Path, name: &str, hosts: &[&str]) -> Result<IdentityFiles, String> {
        let hosts: Vec<String> = hosts.iter().map(|&host| host.to_owned()).collect();
        let mut params = CertificateParams::new(hosts).ctx("identity params")?;
        params
            .subject_alt_names
            .push(SanType::IpAddress(std::net::IpAddr::from([127, 0, 0, 1])));
        params.distinguished_name.push(DnType::CommonName, name);
        // A strict verifier, as Python's since 3.13, takes no certificate without it.
        params.use_authority_key_identifier_extension = true;
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().ctx("identity key")?;
        let certificate = params
            .signed_by(&key, &self.issuer)
            .ctx("identity certificate")?;
        std::fs::create_dir_all(dir).ctx("identity directory")?;
        let files = IdentityFiles {
            certificate: dir.join(format!("{name}.crt")),
            key: dir.join(format!("{name}.key")),
            ca: dir.join("ca.crt"),
        };
        std::fs::write(&files.certificate, certificate.pem()).ctx("write a certificate")?;
        secret(&files.key, &key.serialize_pem())?;
        std::fs::write(&files.ca, &self.ca_pem).ctx("write the CA")?;
        Ok(files)
    }
}

/// The control store: its database file, its port, the server while it runs.
pub struct StoreProcess {
    path: PathBuf,
    pub address: SocketAddr,
    stop: Option<CancellationToken>,
    store: Option<agentrun_cp_store::Store>,
}

impl StoreProcess {
    /// Moves every release `by` into the past, as if the time a released artifact still reaches
    /// its objects had gone by.
    pub fn age_releases(&self, by: Duration) -> Outcome {
        use agentrun_cp_store::backend::{Access, Cond, Lock, Select, Tx, Value};
        use agentrun_cp_store::schema::Table;

        let store = self.store.as_ref().ok_or("the store does not serve")?;
        let by = i64::try_from(by.as_millis()).map_err(|e| e.to_string())?;
        let age = |tx: &mut dyn Tx| {
            let released = Select::from(Table::Artifacts)
                .when(Cond::Eq("state", Value::text("deleting")))
                .lock(Lock::Update);
            for row in tx.select(&released)? {
                let id = Value::text(row.text("artifact_id")?);
                let at = row.opt_int("deleted_at")?.unwrap_or_default() - by;
                tx.update_where(
                    Table::Artifacts,
                    &[Cond::Eq("artifact_id", id)],
                    &[("deleted_at", Value::Int(at))],
                )?;
            }
            Ok(())
        };
        store
            .call_blocking(Access::Write, &age)
            .ctx("age the releases")
    }

    /// How many rows each table holds, by its name.
    pub fn rows(&self) -> Result<Vec<(&'static str, i64)>, String> {
        use agentrun_cp_store::backend::{Access, Tx};
        use agentrun_cp_store::schema::Table;

        let store = self.store.as_ref().ok_or("the store does not serve")?;
        let count = |tx: &mut dyn Tx| {
            Table::ALL
                .iter()
                .map(|table| Ok((table.def().name, tx.count(*table, &[])?)))
                .collect()
        };
        store
            .call_blocking(Access::Read, &count)
            .ctx("count the store's rows")
    }

    /// Opens the database and serves the store API.
    pub fn start(&mut self, runtime: &tokio::runtime::Runtime) -> Outcome {
        let settings = agentrun_cp_store::config::BackendSettings::Sqlite {
            path: self.path.clone(),
        };
        let db = agentrun_cp_store::config::open(
            &settings,
            Arc::new(agentrun_cp_store::backend::SystemClock),
        )
        .map_err(|e| format!("the store's database does not open: {e:?}"))?;
        let tokens = agentrun_cp_store::http::Tokens::new(
            STORE_API_TOKEN.to_owned(),
            STORE_ADMIN_TOKEN.to_owned(),
            STORE_COLLECTOR_TOKEN.to_owned(),
            STORE_SCRAPER_TOKEN.to_owned(),
        )
        .map_err(|e| format!("the store's tokens: {e:?}"))?;
        let store = agentrun_cp_store::Store::new(db, agentrun_cp_store::CallBounds::default());
        self.store = Some(store.clone());
        let state = agentrun_cp_store::http::AppState {
            store,
            tokens: Arc::new(tokens),
            registry: &REGISTRY,
        };
        let stop = CancellationToken::new();
        let address = self.address;
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(address))
            .ctx("the store binds its port")?;
        let token = stop.clone();
        runtime.spawn(async move {
            let _ = axum::serve(listener, agentrun_cp_store::http::router(state))
                .with_graceful_shutdown(async move { token.cancelled().await })
                .await;
        });
        self.stop = Some(stop);
        Ok(())
    }

    /// Stops serving: every call refused at the transport. The database is free once the last call
    /// under way has ended.
    pub fn stop(&mut self) {
        self.store = None;
        if let Some(stop) = self.stop.take() {
            stop.cancel();
        }
    }
}

/// One API server replica.
pub struct Replica {
    pub address: SocketAddr,
    config_text: String,
    pub server: Option<Arc<ApiServer>>,
    stop: Option<CancellationToken>,
    tasks: agentrun_cp_api::tasks::Tasks,
}

/// The cell.
pub struct Cell {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pki: Pki,
    pub runtime: crate::node::Runtime,
    pub store: StoreProcess,
    pub replicas: Vec<Replica>,
    pub nodes: Vec<Node>,
    /// How many nodes the cell was set up with, those left for later among them.
    known: usize,
    admin: Option<CancellationToken>,
    pub tenant: Option<agentrun_identity::TenantId>,
    /// Each node's links, where the cell was set up with them.
    pub links: Vec<NodeLinks>,
    own_sources: bool,
    /// Whether the nodes serve their data plane over TLS alone.
    pub owner_tls: bool,
    no_devices: bool,
}

/// The links between one node and its cell: its calls to the cell, and the cell's calls and
/// fact streams to it.
#[derive(Debug, Clone)]
pub struct NodeLinks {
    pub to_cell: crate::link::Link,
    pub control: crate::link::Link,
    pub facts: crate::link::Link,
}

impl NodeLinks {
    /// Cuts the node off from its cell, both ways.
    pub fn cut(&self) {
        self.to_cell.cut();
        self.control.cut();
        self.facts.cut();
    }

    /// Restores the node's contact with its cell.
    pub fn restore(&self) {
        self.to_cell.restore();
        self.control.restore();
        self.facts.restore();
    }
}

/// How a cell is set up.
#[derive(Clone, Debug)]
pub struct CellSetup {
    pub replicas: usize,
    pub nodes: usize,
    /// Where each replica's derived state lives: `None` in memory, else a Redis URL.
    pub redis: Option<String>,
    pub admin: bool,
    /// Cuttable links between each node and the cell.
    pub links: bool,
    /// Lines appended to each replica's `[api_server]` section.
    pub api_server: String,
    /// Lines appended to each replica's `[e2b]` section.
    pub e2b: String,
    /// Flags appended to the admin worker's.
    pub admin_flags: Vec<String>,
    /// The longest a move's round may take and be its last, in milliseconds.
    pub round_residual_ms: u32,
    /// Lines appended to the tenant `acme`'s section.
    pub tenant: String,
    /// Lines appended to each node's configuration.
    pub node: String,
    /// Of the cell's nodes, the last ones that do not start with it: the replicas know them, and
    /// [`Cell::join`] starts the next one.
    pub later: usize,
    /// The nodes fetch what a request names from servers whose certificates the cell's CA signed
    /// ([`Cell::identity_for`]), and from no other.
    pub own_sources: bool,
    /// The nodes serve their data plane over TLS alone, and not in cleartext.
    pub owner_tls: bool,
    /// The remote processes of the nodes find no device driver on the host.
    pub no_devices: bool,
}

impl Default for CellSetup {
    fn default() -> Self {
        CellSetup {
            replicas: 1,
            nodes: 1,
            redis: None,
            admin: true,
            links: false,
            api_server: String::new(),
            e2b: String::new(),
            admin_flags: Vec::new(),
            round_residual_ms: 200,
            tenant: String::new(),
            node: String::new(),
            later: 0,
            own_sources: false,
            owner_tls: false,
            no_devices: false,
        }
    }
}

/// The start of a template that runs the SDK daemon, on the run's backend.
fn sdk_start() -> serde_json::Value {
    if !crate::real::is_real() {
        return stand_in_start();
    }
    // The application idles; the guest's agent runs the readiness command.
    json!({
        "argv": ["/bin/sleep", "86400"],
        "env": {},
        "readiness": {"probe": {"kind": "exec", "argv": ["/bin/true"]}, "period_ms": 100, "timeout_secs": 60},
        "envd": true
    })
}

/// The start of a template whose image cannot run the SDK's commands, on a real backend.
pub(crate) fn plain_start() -> serde_json::Value {
    let mut start = sdk_start();
    start["envd"] = json!(false);
    start
}

/// How a registered template starts over the simulated backend: the guest double answers the
/// application running, and a guest's ports are the host's, so readiness is a command the host
/// runs.
fn stand_in_start() -> serde_json::Value {
    json!({
        "argv": ["/usr/local/bin/app"],
        "env": {},
        "readiness": {"probe": {"kind": "exec", "argv": ["true"]}, "period_ms": 100, "timeout_secs": 30},
        "envd": true
    })
}

fn node_name(index: usize) -> String {
    crate::slot::node_name(&format!(
        "node-{}",
        char::from(b'a' + u8::try_from(index).unwrap_or(0))
    ))
}

fn instance_of(index: usize) -> String {
    format!(
        "{:032x}",
        0x0190_f000_aaaa_7bbb_8ccc_0000_0000_0000u128 + index as u128 + 1
    )
}

fn replica_text(
    root: &Path,
    index: usize,
    port: u16,
    store: SocketAddr,
    setup: &CellSetup,
) -> String {
    let nodes = setup.nodes;
    let redis = setup.redis.as_deref();
    let api_server = &setup.api_server;
    let round_residual_ms = setup.round_residual_ms;
    let e2b = &setup.e2b;
    let tenant = &setup.tenant;
    let r = root.display();
    // Over a real backend the cell's default guest is the nodes' own (its memory as the kit
    // names it), the size a guest of the test host boots within a create's budget.
    let machine = match crate::real::kit() {
        Ok(kit) if crate::real::is_real() => {
            format!("\ndefault_vcpus = 1\ndefault_mem_mib = {}\n", kit.mem_mib)
        }
        _ => String::new(),
    };
    // The most rounds a running move takes; a run may ask for another count (0: none).
    let rounds = std::env::var("AGENTRUN_ACCEPTANCE_MIGRATION_ROUNDS")
        .ok()
        .and_then(|text| text.parse::<u32>().ok())
        .unwrap_or(3);
    let mut text = format!(
        r#"[api]
listen = "127.0.0.1:{port}"
transport = "loopback-cleartext"

[tls]
certificate_file = "{r}/pki/api-{index}.crt"
key_file = "{r}/pki/api-{index}.key"
ca_file = "{r}/pki/ca.crt"

[api_server]
replica_id = "api-{index}"
public_endpoint = "http://127.0.0.1:{port}"
ingress_endpoint = "http://127.0.0.1:{port}"
boot_snapshot_file = "{r}/api-{index}-boot.json"
{api_server}{machine}

[placement]
domain = "default"
create_wait_timeout_secs = 30
round_interval_ms = 20

[store]
url = "http://{store}"
token_file = "{r}/s/store-api"

[ticket]
signing_key_id = "k1"
signing_seed_file = "{r}/s/ticket-seed"

[e2b]
path_prefix = "/e2b"
{e2b}
[data_plane]
token_file = "{r}/s/dp"

[operator]
token_file = "{r}/s/operator"

[warm_controller]
token_file = "{r}/s/warm"

[migration]
token_file = "{r}/s/migrator"
deadline_secs = 120
stop_timeout_secs = 20
restore_lease_secs = 60
retry_attempts = 3
retry_window_secs = 120
rounds = {rounds}
round_residual_mib = 32
round_residual_ms = {round_residual_ms}
rounds_secs = 10
hold_margin_secs = 60

[[tenants]]
name = "{ACME}"
token_file = "{r}/s/acme"
auth_epoch = 1
e2b_key_file = "{r}/s/acme-e2b"
{tenant}

[[tenants]]
name = "globex"
token_file = "{r}/s/globex"
auth_epoch = 1
"#
    );
    if let Some(url) = redis {
        text.push_str(&format!(
            "\n[redis]\nurl = \"{url}\"\nkey_prefix = \"acceptance\"\ndeadline_ms = 200\n"
        ));
    }
    for at in 0..nodes {
        let name = node_name(at);
        text.push_str(&format!(
            "\n[[nodes]]\nnode_id = \"{name}\"\ninstance_uid = \"{}\"\nidentity_token_file = \"{r}/s/{name}-id\"\ncontrol_token_file = \"{r}/s/{name}-control\"\n",
            instance_of(at)
        ));
    }
    text
}

/// The variable that has this binary run a replica: its index and its cell's directory.
const REPLICA: &str = "AGENTRUN_ACCEPTANCE_REPLICA";

/// How long a replica's process may take to serve.
const SERVES_WITHIN: Duration = Duration::from_secs(30);

fn replica_file(root: &Path, index: usize) -> PathBuf {
    root.join(format!("api-{index}.toml"))
}

/// A replica in a process of its own, which a scenario ends as a host would: with no destructor
/// run and no answer sent.
#[derive(Debug)]
pub struct ReplicaProcess {
    pub address: SocketAddr,
    /// What it says to the store, and hears of it.
    pub store: crate::link::Link,
    child: std::process::Child,
}

impl ReplicaProcess {
    /// Ends it with `SIGKILL`.
    pub fn kill(mut self) -> Outcome {
        ensure!(!self.has_ended(), "the replica ended before it was killed");
        self.child.kill().ctx("kill the replica")?;
        self.child.wait().map(drop).ctx("the killed replica")
    }

    fn has_ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for ReplicaProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// In a child that the harness started for it: serves a replica until it is killed; `None` in
/// every other run of the binary.
pub fn replica_from_env() -> Option<i32> {
    let named = std::env::var(REPLICA).ok()?;
    let served = named.split_once(':').ok_or("an index and a directory");
    let served = served.map_err(str::to_owned).and_then(|(index, root)| {
        let index = index.parse().ctx("the replica's index")?;
        let text = std::fs::read_to_string(replica_file(Path::new(root), index)).ctx("the file")?;
        let runtime = crate::node::Runtime::new("replica", 4)?;
        runtime.block_on(async {
            let _serving = serve_replica(Path::new(root), index, &text).await?;
            std::future::pending::<Outcome>().await
        })
    });
    if let Err(error) = served {
        eprintln!("a replica's process: {error}");
    }
    Some(1)
}

/// Boots replica `index` of the cell at `root` as `text` configures it, and serves it.
async fn serve_replica(
    root: &Path,
    index: usize,
    text: &str,
) -> Result<
    (
        Arc<ApiServer>,
        agentrun_cp_api::tasks::Tasks,
        CancellationToken,
    ),
    String,
> {
    let config =
        ServerConfig::parse(text).map_err(|e| format!("replica {index}'s configuration: {e}"))?;
    let identity = HopIdentity::load(&IdentityFiles {
        certificate: root.join(format!("pki/api-{index}.crt")),
        key: root.join(format!("pki/api-{index}.key")),
        ca: root.join("pki/ca.crt"),
    })
    .ctx("replica identity")?;
    let address = config.api.listen;
    let settings = ConnectorSettings::default();
    let transport = Arc::new(HttpTransport::new(
        Some(PooledConnector::new(identity.clone(), settings)),
        settings.connect_timeout,
    ));
    let derived = match &config.redis {
        Some(redis) => AnyBackend::Redis(
            agentrun_cp_derived::redis::RedisBackend::connect_in_background(
                &redis.url,
                &DerivedConfig {
                    key_prefix: redis.key_prefix.clone(),
                    deadline_ms: redis.deadline_ms,
                    directory_ttl_secs: redis.directory_ttl_secs,
                    directory_batch_max: config.api_server.directory_batch_max,
                    directory_pending_max: config.api_server.directory_pending_max,
                },
            )
            .map_err(|e| format!("redis: {e}"))?,
        ),
        None => AnyBackend::Alone(NoBackend),
    };
    let domain = DomainId::parse(&config.placement.domain).ctx("placement domain")?;
    let placement_settings = PlacementSettings {
        round_interval_ms: config.placement.round_interval_ms,
        node_connect_timeout_ms: config.placement.node_connect_timeout_ms,
        node_request_timeout_ms: config.placement.node_request_timeout_ms,
        create_wait_timeout_secs: config.placement.create_wait_timeout_secs,
        create_retries: config.placement.create_retries,
        clock_skew_allowance_ms: config.placement.clock_skew_allowance_ms,
        ..PlacementSettings::default()
    }
    .validate()
    .map_err(|e| format!("placement settings: {e}"))?;
    let worker_identity = identity.clone();
    let node_connections = config.placement.connector();
    let placer: agentrun_cp_api::server::PlacerFactory =
        Box::new(move |nodes, client, stock_ends| {
            let pool = PooledConnector::<tonic::body::Body>::new(worker_identity, node_connections);
            let strays = Arc::new(agentrun_cp_api::placement::StrayReaper::new(
                Arc::clone(nodes),
                Arc::clone(client),
            )?);
            let worker = PlacementWorker::start(
                WorkerConfig {
                    settings: placement_settings,
                    ..WorkerConfig::new(SchedulerInstanceId::new_v7(), domain)
                },
                WorkerParts {
                    dialer: TlsDialer::new(pool),
                    keyring: Arc::new(AdmittedTokens::new(Arc::clone(client))),
                    membership: Arc::new(TableMembership::new(Arc::clone(nodes))),
                    clock: Arc::new(WorkerClock),
                    strays: Some(Arc::clone(&strays) as Arc<_>),
                    stock_ends: Some(stock_ends),
                },
            )
            .map_err(|source| {
                agentrun_cp_api::ApiError::config(format!("the placement worker: {source}"))
            })?;
            Ok(Arc::new(WorkerPlacer::new(worker, strays)) as Arc<dyn Placer>)
        });
    let facts =
        PooledConnector::<tonic::body::Body>::new(identity.clone(), ConnectorSettings::default());
    let mode = config.transport().map_err(|e| e.to_string())?;
    let server = ApiServer::boot(
        config,
        Parts {
            transport,
            clock: Arc::new(SystemClock::new()),
            registry: &REGISTRY,
            secrets: Arc::new(FileSecrets),
            derived,
            facts: Some(Arc::new(agentrun_cp_api::facts::TlsFactDialer::new(facts))),
            nodes: Arc::default(),
            placer,
        },
    )
    .await
    .map_err(|e| format!("replica {index} does not boot: {e:?}"))?;
    let tasks = server.spawn_tasks();
    let listener = HopListener::bind(
        address,
        ListenerSettings::new(mode, PeerCertificates::WherePresented),
        Some(identity),
    )
    .await
    .map_err(|e| format!("replica {index} cannot listen: {e}"))?;
    let stop = CancellationToken::new();
    let token = stop.clone();
    let router = server.router();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move { token.cancelled().await })
            .await;
    });
    Ok((server, tasks, stop))
}

/// Waits until the cell accepted `node`'s registration.
fn until_registered(node: &Node) -> Outcome {
    let what = format!("{} registers with the cell", node.setup.name);
    if crate::real::is_real() {
        // The daemon says so in its log.
        return until(&what, Duration::from_secs(60), || {
            node.control_log_holds("the cell accepted the node's registration")
        });
    }
    let engine = node.control()?.engine().clone();
    until(&what, Duration::from_secs(30), || {
        engine.identity().tag_accepted()
    })
}

/// The cell runtime's workers: one a host CPU, at least 8 and at most 64.
fn cell_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(8, std::num::NonZeroUsize::get)
        .clamp(8, 64)
}

impl Cell {
    /// A cell as `setup` says: the store, the replicas, the nodes registered, the admin worker.
    pub fn new(setup: &CellSetup) -> Result<Cell, String> {
        let dir = crate::node::short_dir("ac")?;
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("s")).ctx("the secrets' directory")?;
        let pki = Pki::new()?;
        // The cell's replicas, store and admin worker serve on this runtime beside the clients of
        // a burst: on two workers a burst of a thousand would measure the harness.
        let runtime = crate::node::Runtime::new("cell", cell_threads())?;
        for (name, value) in [
            ("store-api", STORE_API_TOKEN),
            ("ticket-seed", TICKET_SEED),
            ("dp", DP_TOKEN),
            ("operator", OPERATOR_TOKEN),
            ("warm", WARM_TOKEN),
            ("migrator", MIGRATOR_TOKEN),
            ("acme", ACME_TOKEN),
            ("acme-e2b", E2B_KEY),
            ("globex", GLOBEX_TOKEN),
        ] {
            secret(&root.join("s").join(name), value)?;
        }
        for at in 0..setup.nodes {
            let name = node_name(at);
            secret(
                &root.join("s").join(format!("{name}-id")),
                &format!("{name}-identity-token-0123456789"),
            )?;
            secret(
                &root.join("s").join(format!("{name}-control")),
                &format!("{name}-control-token-0123456789"),
            )?;
        }
        let ticket_public = agentrun_ticket::TicketIssuer::from_seed_text(
            agentrun_ticket::KeyId::parse("k1").ctx("kid")?,
            TICKET_SEED,
        )
        .ctx("the ticket seed")?
        .issuer_key()
        .public_key_text();
        // Apart from the nodes' keys: each network process reads the key's whole directory.
        std::fs::create_dir_all(root.join("tickets")).ctx("the ticket keys")?;
        std::fs::write(root.join("tickets/k1.pub"), ticket_public).ctx("the ticket key")?;
        let mut store = StoreProcess {
            path: root.join("store.db"),
            address: SocketAddr::from(([127, 0, 0, 1], free_port()?)),
            stop: None,
            store: None,
        };
        store.start(&runtime)?;
        let mut replicas = Vec::new();
        for index in 0..setup.replicas {
            pki.identity(&root.join("pki"), &format!("api-{index}"))?;
            let port = free_port()?;
            replicas.push(Replica {
                address: SocketAddr::from(([127, 0, 0, 1], port)),
                config_text: replica_text(&root, index, port, store.address, setup),
                server: None,
                stop: None,
                tasks: agentrun_cp_api::tasks::Tasks::new(),
            });
        }
        let mut cell = Cell {
            _dir: dir,
            root,
            pki,
            runtime,
            store,
            replicas,
            nodes: Vec::new(),
            known: setup.nodes,
            admin: None,
            tenant: None,
            links: Vec::new(),
            own_sources: setup.own_sources,
            owner_tls: setup.owner_tls,
            no_devices: setup.no_devices,
        };
        for index in 0..cell.replicas.len() {
            cell.start_replica(index)?;
        }
        cell.tenant = cell
            .replicas
            .first()
            .and_then(|replica| replica.server.as_ref())
            .and_then(|server| server.tenants().get(ACME).copied());
        for at in 0..setup.nodes.saturating_sub(setup.later) {
            cell.add_node(at, setup.links, &setup.node)?;
        }
        for node in &cell.nodes {
            until_registered(node)?;
        }
        if setup.admin {
            cell.start_admin(&setup.admin_flags)?;
        }
        Ok(cell)
    }

    /// Publishes a registered template `name` of the tenant `acme` to the cell's origin and
    /// registers it: an overlay root, each object under a copy of its own, its start running the
    /// SDK daemon; and stages and activates a tools release of the host's architecture, one image
    /// with an SDK daemon that the nodes were tested with, which the version pins, and one without.
    ///
    /// Over the simulated backend the root is one layer of stand-in images and the tools images
    /// stand-in bytes. Over a real backend a guest mounts the root and runs the tools, so the root
    /// is the kit's published root and the tools images the kit's tools drives.
    pub fn register_envd_template(&self, name: &str) -> Outcome {
        self.register_root(name, None, None)
    }

    /// Registers a template as [`Cell::register_envd_template`] does, whose guests hold `hooks`.
    pub fn register_hooked_template(&self, name: &str, hooks: &serde_json::Value) -> Outcome {
        let mut start = sdk_start();
        start["hooks"] = hooks.clone();
        self.register_root(name, None, Some(start))
    }

    /// Registers a template as [`Cell::register_envd_template`] does, whose application is the shell
    /// script `runs`, and which is ready once the script `ready` succeeds.
    pub fn register_running_template(&self, name: &str, runs: &str, ready: &str) -> Outcome {
        let mut start = sdk_start();
        start["argv"] = json!(["/bin/sh", "-c", runs]);
        start["readiness"]["probe"]["argv"] = json!(["/bin/sh", "-c", ready]);
        self.register_root(name, None, Some(start))
    }

    /// Publishes the overlay root whose upper manifest is `manifest` (in a complete-local
    /// origin's directory) as template `name` of the tenant `acme`, starting with `start` where
    /// given, and registers it beside the tools release [`Cell::register_envd_template`] stages.
    pub fn register_root_template(
        &self,
        name: &str,
        manifest: &Path,
        start: Option<serde_json::Value>,
    ) -> Outcome {
        self.register_root(name, Some(manifest), start)
    }

    /// Registers the template `base` of the tenant `acme`, as
    /// [`Cell::register_envd_template`] does, and answers its whole name. Over the simulated
    /// backend its workload has the hooks of the template that the nodes are configured with.
    pub fn registered_base(&self) -> Result<String, String> {
        let start = (!crate::real::is_real()).then(|| {
            let hook = |point: &str| {
                json!({
                    "action": {"kind": "exec", "argv": [crate::guest::HOOK_PROGRAM, point]},
                    "mode": "sync", "on_failure": "ignore", "timeout_ms": 60_000
                })
            };
            let mut start = stand_in_start();
            start["hooks"] = json!({
                "before_checkpoint": hook("before_checkpoint"),
                "after_restore": hook("after_restore")
            });
            start
        });
        self.register_root("base", None, start)?;
        let tenant = self.tenant.ok_or("the cell names no tenant `acme`")?;
        Ok(format!("{}/base", tenant.as_str()))
    }

    /// Stages a tools release of stand-in images and makes it the active one.
    pub fn activate_stand_in_tools(&self, name: &str) -> Outcome {
        let objects = self.root.join("origin").join("objects");
        std::fs::create_dir_all(&objects).ctx("the origin's objects")?;
        let tools = upload_stand_in_tools(&objects)?;
        self.activate_tools(name, &tools).map(|_| ())
    }

    /// Stages `tools` as the release of `name` and makes it the active one; answers its name.
    fn activate_tools(&self, name: &str, tools: &[UploadedTools; 2]) -> Result<String, String> {
        let architecture = if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "x86_64"
        };
        let release = format!("acceptance-{name}");
        let images: Vec<_> = tools
            .iter()
            .map(|tools| {
                let mut image = json!({
                    "system": "linux", "architecture": architecture, "flavor": "plain",
                    "digest": tools.digest, "size_bytes": tools.size, "format": "tools-erofs",
                    "tools_version": tools.tools_version, "agent_wire": tools.agent_wire,
                    "copy": tools.copy
                });
                if let Some((version, commit)) = &tools.envd {
                    image["flavor"] = json!("envd");
                    image["envd_version"] = json!(version);
                    image["envd_commit"] = json!(commit);
                }
                image
            })
            .collect();
        let mut stage = json!({"images": images, "origin_id": "origin-a"});
        // A real backend's guest boots the release's kernel: the kit's.
        if crate::real::is_real() {
            let mut kernel = upload_kit_kernel(&self.root.join("origin").join("objects"))?;
            kernel["architecture"] = json!(architecture);
            stage["kernels"] = json!([kernel]);
        }
        crate::raw::conforms::<agentrun_internal_api::models::ToolsReleaseStage>(
            &stage,
            "tools release stage",
        )?;
        for (method, path, body) in [
            (
                "PUT",
                format!("/internal/v1/tools-releases/{release}"),
                Some(&stage),
            ),
            (
                "POST",
                format!("/internal/v1/tools-releases/{release}:activate"),
                None,
            ),
        ] {
            let answer = crate::raw::call(
                self.store.address,
                method,
                &path,
                STORE_ADMIN_TOKEN,
                &[],
                body,
            )?;
            ensure!(
                answer.status == 200,
                "{method} {path} answered {}: {}",
                answer.status,
                answer.body
            );
        }
        Ok(release)
    }

    fn register_root(
        &self,
        name: &str,
        manifest: Option<&Path>,
        start: Option<serde_json::Value>,
    ) -> Outcome {
        let tenant = self.tenant.ok_or("the cell names no tenant `acme`")?;
        let objects = self.root.join("origin").join("objects");
        std::fs::create_dir_all(&objects).ctx("the origin's objects")?;
        let (root, tools) = if crate::real::is_real() {
            let kit = crate::real::kit()?;
            (
                upload_root(manifest.unwrap_or(&kit.root_manifest), &objects)?,
                upload_kit_tools(&objects)?,
            )
        } else if let Some(manifest) = manifest {
            (
                upload_root(manifest, &objects)?,
                upload_stand_in_tools(&objects)?,
            )
        } else {
            (
                self.upload_stand_in_root(name, tenant, &objects)?,
                upload_stand_in_tools(&objects)?,
            )
        };
        let release = self.activate_tools(name, &tools)?;
        let start = start.unwrap_or_else(sdk_start);
        let registration: agentrun_sdk::models::TemplateRegistration =
            crate::steps::model(json!({
                "backend": crate::real::backend().node_file_name(),
                "manifest_digest": root.manifest_digest,
                "manifest": root.manifest,
                "chain": root.chain,
                "lower_manifests": root.lower_manifests,
                "origin": "origin-a",
                "root": root.root,
                "copies": root.copies,
                "tools_release": release,
                "start": start
            }))?;
        let template = agentrun_sdk::TemplateName::new(tenant, name).ctx("template name")?;
        let client = self.client(0)?;
        self.block_on(async {
            // Each replica reads the policies and the tools releases in rounds of seconds; read both
            // now, so its tools catalog names the image's SDK daemon before the first call.
            for replica in &self.replicas {
                if let Some(server) = &replica.server {
                    server
                        .refresh_policies()
                        .await
                        .ctx("a replica's policy poll")?;
                    server
                        .refresh_tools()
                        .await
                        .ctx("a replica's read of the tools releases")?;
                }
            }
            client
                .register_template(&template, &registration)
                .await
                .ctx("register the template")
                .map(drop)
        })
    }

    /// Encodes stand-in images of an overlay root of one layer for `tenant` and uploads every
    /// object the encode wrote into `objects`: a lower of 2 MiB and an upper of 8 MiB, each
    /// holding one filled block, which only the simulated backend's guest takes.
    fn upload_stand_in_root(
        &self,
        name: &str,
        tenant: agentrun_identity::TenantId,
        objects: &Path,
    ) -> Result<PublishedRoot, String> {
        use agentrun_artifact_format::{FilesystemProfile, RootRole};
        use agentrun_image_builder::{EncodeOptions, RemoteImage};
        const MIB: u64 = 1 << 20;
        let work = self.root.join(format!("publish-{name}"));
        let out = work.join("out");
        std::fs::create_dir_all(&out).ctx("the publication's directory")?;
        let image = |file: &str, size: u64, fill: u8| -> Result<PathBuf, String> {
            let path = work.join(file);
            let handle = std::fs::File::create(&path).ctx("an image")?;
            handle.set_len(size).ctx("size an image")?;
            std::os::unix::fs::FileExt::write_all_at(&handle, &[fill; 4096], 0)
                .ctx("fill an image")?;
            Ok(path)
        };
        let encode = |path: &Path, role: RootRole, filesystem: FilesystemProfile| {
            let encoded = RemoteImage::encode(
                path,
                role,
                filesystem,
                None,
                agentrun_identity::ArtifactId::new_v7(false, tenant),
                &out,
                &EncodeOptions::default(),
            )
            .ctx("encode an image")?;
            Ok::<_, String>(encoded.manifest)
        };
        let layer = encode(
            &image("layer.erofs", 2 * MIB, 0x10)?,
            RootRole::OverlayLower,
            FilesystemProfile::Erofs {
                block_size: 4096,
                inline_data: false,
                incompat_features: 0,
                extra_devices: 0,
            },
        )?;
        let upper = encode(
            &image("upper.ext4", 8 * MIB, 0x20)?,
            RootRole::OverlayUpper {
                layers: vec![layer.digest()],
                metadata: None,
                direct: Vec::new(),
                runtime: None,
            },
            FilesystemProfile::Ext4 {
                block_size: 4096,
                incompat_features: 0x2c2,
                ro_compat_features: 0,
            },
        )?;
        // Every object the manifests name under a copy of its own, as an operator's tool uploads it.
        let named: std::collections::BTreeSet<String> = [&layer, &upper]
            .into_iter()
            .flat_map(|image| image.blobs.iter().map(|blob| blob.digest.to_string()))
            .collect();
        let copies = (named.iter())
            .map(|object| upload_object(&out.join(object), object, objects))
            .collect::<Result<Vec<_>, _>>()?;
        let chain = upper
            .blobs
            .iter()
            .find(|blob| blob.name == "chain")
            .ok_or("the upper names no chain")?
            .digest
            .to_string();
        let root = copies
            .iter()
            .find(|copy| copy["name"] == chain.as_str())
            .cloned()
            .ok_or("the chain has no copy")?;
        let document = std::fs::read_to_string(out.join(&chain));
        Ok(PublishedRoot {
            manifest_digest: upper.digest().to_string(),
            manifest: manifest_json(&upper)?,
            chain: document.ctx("read the root's disk chain document")?,
            lower_manifests: vec![manifest_json(&layer)?],
            root,
            copies,
        })
    }
}

/// Uploads the overlay root whose upper manifest is `manifest` into `objects`: the upper, its
/// disk chain document, and the layers and metadata image the document names, each object
/// under a copy of its own.
fn upload_root(manifest: &Path, objects: &Path) -> Result<PublishedRoot, String> {
    {
        use agentrun_artifact_format::{DiskChainDocument, Manifest, ObjectName, RootRole};
        let dir = manifest
            .parent()
            .ok_or("the root manifest is in no directory")?;
        let read_manifest = |path: &Path| {
            let bytes = std::fs::read(path).ctx("read a root manifest")?;
            Manifest::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
        };
        let chain_of = |manifest: &agentrun_artifact_format::Frozen<Manifest>| {
            manifest
                .blobs
                .iter()
                .find(|blob| blob.name == "chain")
                .map(|blob| ObjectName::Content(blob.digest).to_string())
                .ok_or_else(|| format!("{} names no disk chain document", manifest.digest()))
        };
        let upper = read_manifest(manifest)?;
        let chain = chain_of(&upper)?;
        let text =
            std::fs::read_to_string(dir.join(&chain)).ctx("read the root's disk chain document")?;
        let document = DiskChainDocument::decode(text.as_bytes())
            .map_err(|e| format!("the root's disk chain document: {e}"))?;
        let mut images = Vec::new();
        if let RootRole::OverlayUpper {
            layers, metadata, ..
        } = &document.root
        {
            for digest in layers.iter().chain(metadata) {
                images.push(read_manifest(&dir.join(digest.to_string()))?);
            }
        }
        let lower_manifests = images
            .iter()
            .map(manifest_json)
            .collect::<Result<Vec<_>, _>>()?;
        images.push(upper);
        let mut copies: Vec<serde_json::Value> = Vec::new();
        for image in &images {
            for blob in &image.blobs {
                let object = ObjectName::Content(blob.digest).to_string();
                if copies.iter().any(|copy| copy["name"] == object.as_str()) {
                    continue;
                }
                copies.push(upload_object(&dir.join(&object), &object, objects)?);
            }
        }
        let top = images.last().ok_or("the root names no image")?;
        let root = copies
            .iter()
            .find(|copy| copy["name"] == chain.as_str())
            .cloned()
            .ok_or("the root's document has no copy")?;
        Ok(PublishedRoot {
            manifest_digest: top.digest().to_string(),
            manifest: manifest_json(top)?,
            chain: text,
            lower_manifests,
            root,
            copies,
        })
    }
}

impl Cell {
    /// The identity the cell's CA issued to `name`.
    pub fn identity(&self, name: &str) -> Result<HopIdentity, String> {
        HopIdentity::load(&IdentityFiles {
            certificate: self.root.join(format!("pki/{name}.crt")),
            key: self.root.join(format!("pki/{name}.key")),
            ca: self.root.join("pki/ca.crt"),
        })
        .ctx("an identity of the cell")
    }

    /// Has replica `index` sign tickets with the key `kid` of `seed` from now on, where the
    /// verifiers hold `verifiers`, by their IDs and public halves.
    pub fn sign_with(
        &mut self,
        index: usize,
        kid: &str,
        seed: &str,
        verifiers: &[(&str, &str)],
    ) -> Outcome {
        let file = self.root.join("s").join(format!("ticket-seed-{kid}"));
        secret(&file, seed)?;
        let replica = &mut self.replicas[index];
        let mut text: toml::Table = toml::from_str(&replica.config_text).ctx("the file")?;
        let keys = verifiers.iter().map(|(kid, public)| {
            toml::Value::Table(toml::Table::from_iter([
                ("kid".to_owned(), toml::Value::from(*kid)),
                ("public_key".to_owned(), toml::Value::from(*public)),
            ]))
        });
        let ticket = text
            .get_mut("ticket")
            .and_then(toml::Value::as_table_mut)
            .ok_or("the file has no [ticket]")?;
        ticket.insert("signing_key_id".to_owned(), toml::Value::from(kid));
        let seed_file = toml::Value::from(file.display().to_string());
        ticket.insert("signing_seed_file".to_owned(), seed_file);
        ticket.insert(
            "verifier_keys".to_owned(),
            toml::Value::Array(keys.collect()),
        );
        replica.config_text = toml::to_string(&text).ctx("the file")?;
        let config = ServerConfig::parse(&replica.config_text).ctx("the new configuration")?;
        let server = replica.server.clone().ok_or("the replica does not run")?;
        self.runtime
            .block_on(server.reload(config))
            .ctx("the replica's reload")
    }

    /// Boots replica `index` over the store and serves it.
    pub fn start_replica(&mut self, index: usize) -> Outcome {
        let replica = &self.replicas[index];
        let serving = serve_replica(&self.root, index, &replica.config_text);
        let (server, tasks, stop) = self.runtime.block_on(serving)?;
        let replica = &mut self.replicas[index];
        replica.server = Some(server);
        replica.tasks = tasks;
        replica.stop = Some(stop);
        Ok(())
    }

    /// Runs replica `index` as a process of its own from here on, over a link to the store.
    pub fn start_replica_process(&mut self, index: usize) -> Result<ReplicaProcess, String> {
        self.kill_replica(index);
        let store = crate::link::Link::start(&self.runtime, self.store.address)?;
        let text = &self.replicas[index].config_text;
        let mut text: toml::Table = toml::from_str(text).ctx("the file")?;
        let section = text.get_mut("store").and_then(toml::Value::as_table_mut);
        let url = toml::Value::from(format!("http://{}", store.address));
        (section.ok_or("the file has no [store]")?).insert("url".to_owned(), url);
        let text = toml::to_string(&text).ctx("the file")?;
        std::fs::write(replica_file(&self.root, index), text).ctx("the file")?;
        let exe = std::env::current_exe().ctx("the acceptance binary")?;
        let child = std::process::Command::new(exe)
            .env(REPLICA, format!("{index}:{}", self.root.display()))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn()
            .ctx("a replica's process")?;
        let mut process = ReplicaProcess {
            address: self.replicas[index].address,
            store,
            child,
        };
        until("the replica's process is ready", SERVES_WITHIN, || {
            let ready = crate::raw::call(process.address, "GET", "/readyz", "", &[], None);
            ready.is_ok_and(|answer| answer.status == 200) || process.has_ended()
        })?;
        ensure!(!process.has_ended(), "the replica's process ended");
        Ok(process)
    }
    /// Kills replica `index`: its listener closes and its tasks stop where they stand.
    pub fn kill_replica(&mut self, index: usize) {
        let replica = &mut self.replicas[index];
        if let Some(stop) = replica.stop.take() {
            stop.cancel();
        }
        // Dropping the set stops each of them.
        drop(std::mem::take(&mut replica.tasks));
        replica.server = None;
    }

    /// Adds managed node `at`, registered with replica 0.
    /// Starts the next of the nodes the cell left for later, with `lines` appended to its
    /// configuration, and waits until each replica's placement step may place on it; answers its
    /// index.
    pub fn join(&mut self, lines: &str) -> Result<usize, String> {
        let at = self.nodes.len();
        self.add_node(at, false, lines)?;
        until_registered(&self.nodes[at])?;
        let node = agentrun_scheduling::NodeKey::new(
            agentrun_identity::NodeId::parse(&node_name(at)).ctx("the node's ID")?,
            agentrun_identity::InstanceId::parse(&instance_of(at)).ctx("the node's incarnation")?,
        );
        let servers: Vec<_> = self
            .replicas
            .iter()
            .filter_map(|replica| replica.server.as_ref())
            .collect();
        until(
            &format!("a start may go to {}", node_name(at)),
            Duration::from_secs(30),
            || {
                // A node just heard of is live before it stated its free disk, and is passed over.
                servers.iter().all(|server| {
                    server.state().placer.node_facts().iter().any(|facts| {
                        facts.key == node && facts.placeable && facts.free_disk_mib.is_some()
                    })
                })
            },
        )?;
        Ok(at)
    }

    fn add_node(&mut self, at: usize, links: bool, lines: &str) -> Outcome {
        let name = node_name(at);
        let files = self.pki.identity(&self.root.join("pki"), &name)?;
        let fact = free_port()?;
        let links = if links {
            let to_cell = crate::link::Link::start(&self.runtime, self.replicas[0].address)?;
            // The node's listeners are not bound yet: the links are pointed at them once they are.
            let unbound = SocketAddr::from(([127, 0, 0, 1], 1));
            Some(NodeLinks {
                to_cell,
                control: crate::link::Link::start(&self.runtime, unbound)?,
                facts: crate::link::Link::start(
                    &self.runtime,
                    SocketAddr::from(([127, 0, 0, 1], fact)),
                )?,
            })
        } else {
            None
        };
        let cell = match &links {
            Some(links) => format!("http://{}", links.to_cell.address),
            None => format!("http://{}", self.replicas[0].address),
        };
        let identity = format!(
            "cert_file = \"{}\"\nkey_file = \"{}\"\nca_file = \"{}\"\n",
            files.certificate.display(),
            files.key.display(),
            files.ca.display()
        );
        let mut extra = format!("\n[tls]\n{identity}{lines}");
        if self.owner_tls {
            extra.push_str("\n[network.ingress]\ntransport = \"tls\"\n\n[network.ingress.tls]\n");
            extra.push_str(&identity);
        }
        let setup = NodeSetup {
            name: name.clone(),
            cell: Some(cell),
            extra,
            trusts: self.own_sources.then(|| files.ca.clone()),
            origin: true,
            no_devices: self.no_devices,
        };
        let mut node = Node::managed(
            setup,
            Managed {
                instance: instance_of(at),
                fact_port: fact,
                ticket_key: self.root.join("tickets/k1.pub"),
                identity_token: format!("{name}-identity-token-0123456789"),
                control_token: format!("{name}-control-token-0123456789"),
                origin: self.root.join("origin"),
                advertise: links
                    .as_ref()
                    .map(|links| (links.control.address, links.facts.address)),
            },
        )?;
        if let Some(links) = links {
            links.control.retarget(node.api);
            self.links.push(links);
        }
        node.start()?;
        self.nodes.push(node);
        Ok(())
    }

    /// Starts the admin worker.
    pub fn start_admin(&mut self, extra: &[String]) -> Outcome {
        let mut arguments = vec![
            "agentrun-admin".to_owned(),
            "--worker-id".to_owned(),
            "admin-0".to_owned(),
            "--store-url".to_owned(),
            format!("http://{}", self.store.address),
            "--interval-secs".to_owned(),
            "1".to_owned(),
        ];
        for replica in &self.replicas {
            arguments.push("--api-server-url".to_owned());
            arguments.push(format!("http://{}", replica.address));
        }
        // The worker's identity: it dials each node's fact stream over mutual TLS, as the warm
        // controller and the reaper read stock and liveness from the facts.
        let files = self.pki.identity(&self.root.join("pki"), "admin-0")?;
        for (flag, path) in [
            ("--tls-cert", &files.certificate),
            ("--tls-key", &files.key),
            ("--tls-ca", &files.ca),
        ] {
            arguments.push(flag.to_owned());
            arguments.push(path.display().to_string());
        }
        arguments.extend(extra.iter().cloned());
        let flags = <agentrun_cp_admin::config::Flags as clap::Parser>::try_parse_from(&arguments)
            .map_err(|e| format!("the admin worker's flags: {e}"))?;
        let node_tokens: Vec<String> = (0..self.known)
            .map(|at| {
                let name = node_name(at);
                format!("{name}={name}-control-token-0123456789")
            })
            .collect();
        let node_tokens = node_tokens.join(" ");
        let token = |text: &str| Token::parse(text).map_err(|e| e.to_string());
        let tokens = agentrun_cp_admin::config::Tokens {
            store: token(STORE_ADMIN_TOKEN)?,
            node_control: NodeTokens::parse(&node_tokens).map_err(|e| e.to_string())?,
            warm_controller: Some(token(WARM_TOKEN)?),
            migrator: Some(token(MIGRATOR_TOKEN)?),
            toolkit_seal: Arc::default(),
        };
        let epoch = agentrun_identity::ProcessEpoch::new_v7();
        let stop = CancellationToken::new();
        let token = stop.clone();
        let built = self
            .runtime
            .block_on(async { agentrun_cp_admin::production::build(&flags, tokens, epoch) })
            .map_err(|e| format!("the admin worker does not build: {e:?}"))?;
        let worker = Arc::new(agentrun_cp_admin::worker::Worker::new(built, epoch));
        self.runtime.spawn(async move {
            worker.run(async move { token.cancelled().await }).await;
        });
        self.admin = Some(stop);
        Ok(())
    }

    /// An operator's retirement of node `index`'s incarnation in the control store: the
    /// positive evidence that its host is lost.
    pub fn retire(&self, index: usize) -> Result<(), String> {
        let path = format!(
            "/internal/v1/registry/nodes/{}/incarnations/{}?confirm=true",
            node_name(index),
            instance_of(index)
        );
        let answer = crate::raw::call(
            self.store.address,
            "DELETE",
            &path,
            STORE_ADMIN_TOKEN,
            &[],
            None,
        )?;
        if answer.status >= 300 {
            return Err(format!(
                "the retirement of node {index} is refused: {} {}",
                answer.status, answer.body
            ));
        }
        Ok(())
    }

    /// Waits until each node's remote process is told every other node of the cell as a range
    /// member (the control process asks the cell every 2 s and writes what it answers): a peer
    /// read between two nodes is then answered rather than refused as busy. A scenario that cuts
    /// a node off from the cell waits first, so the node's view does not stay short of a peer.
    pub fn until_peers_known(&self) -> Outcome {
        for node in &self.nodes {
            let record = node
                .configuration
                .node
                .run_dir
                .join("remote.range-members.json");
            let others: Vec<String> = self
                .nodes
                .iter()
                .filter(|other| other.setup.name != node.setup.name)
                .map(|other| format!("{}/", other.setup.name))
                .collect();
            let names_all = || {
                let Some(value) = std::fs::read(&record)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                else {
                    return false;
                };
                let instances: Vec<&str> = value["members"]
                    .as_array()
                    .map(|members| {
                        members
                            .iter()
                            .filter_map(|member| member["node_instance"].as_str())
                            .collect()
                    })
                    .unwrap_or_default();
                others.iter().all(|prefix| {
                    instances
                        .iter()
                        .any(|instance| instance.starts_with(prefix.as_str()))
                })
            };
            crate::node::until(
                &format!("{} knows its peers", node.setup.name),
                Duration::from_secs(30),
                names_all,
            )?;
        }
        Ok(())
    }

    /// Starts a migration of `sandbox` to `target` through replica 0, as the migrator does.
    /// The move completes even where a slow host copies no round of the guest's memory within the
    /// convergence limit, as an evacuation's does: the scenarios check the move, not its speed.
    /// It waits first until the replica knows every node's peer endpoint. The remote process opens
    /// it after its channel, so on a slow host a node registers without it and states it up to a
    /// second later; until then no sandbox moves from the node or to it.
    pub fn migrate(
        &self,
        sandbox: &str,
        target: &str,
        key: &str,
    ) -> Result<crate::raw::Answer, String> {
        self.until_peers_known()?;
        let request = serde_json::json!({
            "sandbox_id": sandbox,
            "target_node_id": target,
            "source_node_id": null,
            "on_timeout": "force_complete"
        });
        crate::raw::conforms::<agentrun_internal_api::models::MigrationRequest>(
            &request,
            "migration",
        )?;
        crate::raw::call(
            self.replicas[0].address,
            "POST",
            "/internal/v1/migrations",
            MIGRATOR_TOKEN,
            &[("idempotency-key", key)],
            Some(&request),
        )
    }

    /// A call to the control store as an API server makes it.
    pub fn store_call(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<crate::raw::Answer, String> {
        crate::raw::call(
            self.store.address,
            method,
            path,
            STORE_API_TOKEN,
            &[],
            Some(body),
        )
    }

    /// The instance UID of node `index`, as 32 hex digits.
    pub fn instance_uid(&self, index: usize) -> String {
        instance_of(index)
    }

    /// The anchor of sandbox `id` as the control store holds it.
    pub fn anchor(&self, id: &str) -> Result<serde_json::Value, String> {
        let answer = crate::raw::call(
            self.store.address,
            "GET",
            &format!("/internal/v1/anchors/{id}"),
            STORE_API_TOKEN,
            &[],
            None,
        )?;
        if answer.status >= 300 {
            return Err(format!("the anchor read answers {}", answer.status));
        }
        Ok(answer.body)
    }

    /// An identity `name` of the cell's CA for the hosts `hosts`.
    pub fn identity_for(&self, name: &str, hosts: &[&str]) -> Result<IdentityFiles, String> {
        self.pki.identity_of(&self.root.join("pki"), name, hosts)
    }

    /// The tenant's client of replica `index`.
    pub fn client(&self, index: usize) -> Result<agentrun_sdk::Client, String> {
        self.client_with(index, ACME_TOKEN)
    }

    /// A client of replica `index` under `token`.
    pub fn client_with(&self, index: usize, token: &str) -> Result<agentrun_sdk::Client, String> {
        agentrun_sdk::Client::builder(format!("http://{}", self.replicas[index].address))
            .token(token)
            .request_timeout(Duration::from_secs(40))
            .build()
            .ctx("a cell client")
    }

    /// The tenant's client of replica `index` that sends each call once: no retry turns a
    /// retryable refusal into a later answer.
    pub fn client_once(&self, index: usize) -> Result<agentrun_sdk::Client, String> {
        self.client_once_within(index, Duration::from_secs(40))
    }

    /// [`Cell::client_once`] with each call bounded by `timeout`: a burst's call waits longer
    /// than the slowest step it measures, so no timeout inside the step is counted as its answer.
    pub fn client_once_within(
        &self,
        index: usize,
        timeout: Duration,
    ) -> Result<agentrun_sdk::Client, String> {
        agentrun_sdk::Client::builder(format!("http://{}", self.replicas[index].address))
            .token(ACME_TOKEN)
            .request_timeout(timeout)
            .retry_policy(agentrun_sdk::RetryPolicy::NONE)
            .build()
            .ctx("a cell client")
    }

    /// The cell's runtime, for who changes its nodes meanwhile.
    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    /// Runs `future` on the cell's runtime.
    pub fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }

    /// The VMMs every node runs.
    pub fn live_vmms(&self) -> usize {
        self.nodes.iter().map(Node::live_vmms).sum()
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        if let Some(stop) = self.admin.take() {
            stop.cancel();
        }
        self.nodes.clear();
        for index in 0..self.replicas.len() {
            self.kill_replica(index);
        }
        self.store.stop();
    }
}

/// A template root on the cell's origin: what its registration names.
struct PublishedRoot {
    manifest_digest: String,
    manifest: serde_json::Value,
    /// The root's disk chain document.
    chain: String,
    lower_manifests: Vec<serde_json::Value>,
    /// The copy of the root's disk chain document.
    root: serde_json::Value,
    copies: Vec<serde_json::Value>,
}

/// A tools image on the cell's origin: what a tools release's image names.
struct UploadedTools {
    digest: String,
    copy: String,
    size: u64,
    tools_version: String,
    agent_wire: String,
    /// The version and the commit of the SDK daemon it holds, where it holds one.
    envd: Option<(String, String)>,
}

fn manifest_json(
    manifest: &agentrun_artifact_format::Frozen<agentrun_artifact_format::Manifest>,
) -> Result<serde_json::Value, String> {
    serde_json::from_slice(manifest.bytes()).ctx("a manifest's JSON")
}

/// Copies the file at `path`, object `object`, into the origin's `objects` under a new copy,
/// and answers the copy as a registration names it.
fn upload_object(path: &Path, object: &str, objects: &Path) -> Result<serde_json::Value, String> {
    let copy = agentrun_identity::CopyId::new_v7().to_string();
    std::fs::copy(path, objects.join(format!("{object}.{copy}")))
        .map_err(|e| format!("upload {}: {e}", path.display()))?;
    Ok(json!({"name": object, "copy": copy}))
}

/// Uploads 2 MiB of stand-in bytes for each tools image, one with an SDK daemon that a node was
/// tested with and one without: only the simulated backend's guest takes them.
fn upload_stand_in_tools(objects: &Path) -> Result<[UploadedTools; 2], String> {
    let upload = |fill: u8, envd: Option<(&str, &str)>| -> Result<UploadedTools, String> {
        let bytes = vec![fill; 2 << 20];
        let digest = agentrun_identity::ObjectDigest::of_bytes(&bytes).to_string();
        let copy = agentrun_identity::CopyId::new_v7().to_string();
        std::fs::write(objects.join(format!("{digest}.{copy}")), &bytes)
            .ctx("upload the tools image")?;
        Ok(UploadedTools {
            digest,
            copy,
            size: 2 << 20,
            tools_version: "2.3.0".to_owned(),
            agent_wire: "1.0".to_owned(),
            envd: envd.map(|(version, commit)| (version.to_owned(), commit.to_owned())),
        })
    };
    Ok([
        upload(0x7e, Some(agentrun_node::QUALIFIED_DAEMONS[0]))?,
        upload(0x7d, None)?,
    ])
}

/// Uploads the kit's guest kernel, and answers the release's kernel as its attestation names it
/// (all but the architecture).
fn upload_kit_kernel(objects: &Path) -> Result<serde_json::Value, String> {
    let kit = crate::real::kit()?;
    let attestation = PathBuf::from(format!("{}.manifest", kit.kernel.display()));
    let text = std::fs::read_to_string(&attestation)
        .map_err(|e| format!("the kernel attestation {}: {e}", attestation.display()))?;
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::to_owned)
            .ok_or_else(|| format!("the kernel attestation names no {key}"))
    };
    let digest = format!("sha256:{}", field("kernel_sha256")?);
    let size = std::fs::metadata(&kit.kernel)
        .ctx("the guest kernel")?
        .len();
    let mut uploaded = upload_object(&kit.kernel, &digest, objects)?;
    // The kit's kernel is the one this host's guests boot.
    let virt = match Path::new("/sys/module/kvm_pvm").exists() {
        true => "pvm",
        false => "hardware",
    };
    Ok(json!({
        "backend": crate::real::backend().node_file_name(),
        "virt": virt,
        "digest": digest,
        "size_bytes": size,
        "release": field("kernel_release")?,
        "copy": uploaded["copy"].take()
    }))
}

/// Uploads the kit's two tools drives, each as [`upload_kit_drive`] does: the one with the SDK
/// daemon, and the one without it.
fn upload_kit_tools(objects: &Path) -> Result<[UploadedTools; 2], String> {
    let kit = crate::real::kit()?;
    let tools = [
        upload_kit_drive(&kit.tools, objects)?,
        upload_kit_drive(&kit.plain_tools, objects)?,
    ];
    ensure!(
        tools[0].envd.is_some() && tools[1].envd.is_none(),
        "{} holds the SDK daemon, and {} none: build the two",
        kit.tools.display(),
        kit.plain_tools.display()
    );
    Ok(tools)
}

/// Uploads the tools drive at `path`, named by the digest, size and versions its attestation
/// records.
fn upload_kit_drive(path: &Path, objects: &Path) -> Result<UploadedTools, String> {
    let attestation = PathBuf::from(format!("{}.manifest", path.display()));
    let text = std::fs::read_to_string(&attestation)
        .map_err(|e| format!("the tools attestation {}: {e}", attestation.display()))?;
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::to_owned)
    };
    let digest = format!(
        "sha256:{}",
        field("tools_sha256").ok_or("the tools attestation names no digest")?
    );
    let size = std::fs::metadata(path).ctx("the tools drive")?.len();
    let mut uploaded = upload_object(path, &digest, objects)?;
    let copy = uploaded["copy"]
        .take()
        .as_str()
        .map(str::to_owned)
        .ok_or("the tools drive has no copy")?;
    Ok(UploadedTools {
        digest,
        copy,
        size,
        tools_version: field("tools_version").ok_or("the tools attestation names no version")?,
        agent_wire: field("agent_wire_version")
            .ok_or("the tools attestation names no agent wire")?,
        envd: field("envd_version").zip(field("envd_commit")),
    })
}
