//! `agentrun-api-server`: one API server replica. It reads its configuration and secrets, boots
//! from the control store (or its boot snapshot), serves every route on one listener, and reloads
//! its tenants, credentials and nodes on `SIGHUP`. `--check` validates a configuration file and
//! exits.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::addresses::NodeGuard;
use agentrun_cp_api::clock::{Clock, SystemClock};
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::facts::{FactDialer, TlsFactDialer};
use agentrun_cp_api::listen::{self, ConnectionBounds, Stop};
use agentrun_cp_api::metrics::{API_EVENTS, API_METRICS, API_REQUESTS, REPLICA_METRICS};
use agentrun_cp_api::placement::{
    AdmittedTokens, NoPlacement, Placer, StrayReaper, TableMembership, WorkerPlacer,
};
use agentrun_cp_api::registry::NodeTable;
use agentrun_cp_api::routes::Served;
use agentrun_cp_api::server::{ApiServer, FileSecrets, Parts, check_secrets};
use agentrun_cp_api::times::CREATE_METRICS;
use agentrun_cp_api::transport::{HttpTransport, KEPT_UNUSED};
use agentrun_cp_derived::{DerivedConfig, NoBackend};
use agentrun_cp_placement::client::TlsDialer;
use agentrun_cp_placement::planner::PlannerSettings;
use agentrun_cp_placement::worker::{
    PlacementWorker, SystemClock as WorkerClock, WorkerConfig, WorkerParts,
};
use agentrun_identity::SchedulerInstanceId;
use agentrun_metrics::{Exporter, Registry};
use agentrun_scheduling::DomainId;
use agentrun_tls::{
    ConnectorSettings, HopIdentity, HopListener, IdentityFiles, ListenerSettings, PeerCertificates,
    PeerGuard, PooledConnector,
};
use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind};

/// One API server replica.
#[derive(Debug, Parser)]
#[command(name = "agentrun-api-server", version)]
struct Flags {
    /// The configuration file.
    #[arg(long, default_value = "/etc/agentrun-api-server/api-server.toml")]
    config: PathBuf,
    /// Validates the configuration file and exits; `--check=full` reads the secret files and the
    /// certificate it names too.
    #[arg(long, value_enum, num_args = 0..=1, require_equals = true, default_missing_value = "file")]
    check: Option<Check>,
    /// Copies the files of a mounted Secret into the directory of `--into`, as this process may read
    /// them, prints their names and exits. Needs no configuration: a pod's first container runs it.
    #[arg(long, value_name = "DIR", requires = "into")]
    install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    into: Option<PathBuf>,
}

/// What a check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Check {
    /// The configuration file alone.
    File,
    /// Every file a start reads.
    Full,
}

static REGISTRY: Registry = Registry::new();

/// How long a stopping replica waits, after it cut the requests that still ran, for the sandboxes
/// they leave to be killed.
const STOP_SETTLE: Duration = Duration::from_secs(5);

/// How long the connections that were cut may take to end.
const STOP_CUT: Duration = Duration::from_secs(1);

/// How long the exit waits for blocking calls that still run.
const STOP_BLOCKING: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        return match agentrun_secret_file::install_secrets(from, into) {
            Ok(names) => {
                println!("agentrun-api-server: installed {}", names.join(", "));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-api-server: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let config = match ServerConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-api-server: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(check) = flags.check {
        let checked = match check {
            Check::File => Ok(()),
            Check::Full => check_files(&config),
        };
        return match checked {
            Ok(()) => {
                println!("{}: valid", flags.config.display());
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("agentrun-api-server: {message}");
                ExitCode::FAILURE
            }
        };
    }
    let style = match agentrun_telemetry::LogStyle::from_env() {
        Ok(style) => style,
        Err(error) => {
            eprintln!("agentrun-api-server: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _logs = match agentrun_telemetry::init(
        "agentrun-api-server",
        env!("CARGO_PKG_VERSION"),
        &style,
        agentrun_telemetry::LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("agentrun-api-server: {error}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(error = %error, "cannot start the runtime");
            return ExitCode::FAILURE;
        }
    };
    let served = runtime.block_on(run(flags.config, config));
    runtime.shutdown_timeout(STOP_BLOCKING);
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The transport identity `[tls]` names.
fn identity_of(config: &ServerConfig) -> Result<Option<HopIdentity>, String> {
    let Some(tls) = &config.tls else {
        return Ok(None);
    };
    HopIdentity::load(&IdentityFiles {
        certificate: tls.certificate_file.clone(),
        key: tls.key_file.clone(),
        ca: tls.ca_file.clone(),
    })
    .map(Some)
    .map_err(|e| format!("the transport identity: {e}"))
}

/// Reads every file that a start reads, so that what would fail the start fails before the running
/// replica is stopped.
fn check_files(config: &ServerConfig) -> Result<(), String> {
    check_secrets(config, &FileSecrets).map_err(|e| e.to_string())?;
    let validity = identity_of(config)?.and_then(|identity| identity.validity());
    let now = SystemClock::new().unix_ms() / 1_000;
    let now = i64::try_from(now).unwrap_or(i64::MAX);
    match validity {
        Some(valid) if now < valid.not_before || now >= valid.not_after => Err(format!(
            "the transport identity: the certificate is valid from {} to {} (Unix seconds), and \
             now is {now}",
            valid.not_before, valid.not_after
        )),
        _ => Ok(()),
    }
}

/// The signals a replica acts on. They are taken before the boot: until a process takes them,
/// each ends it, and a tool that writes the configuration and sends `SIGHUP` right after a start
/// would kill the replica.
struct Signals {
    hangup: Signal,
    terminate: Signal,
    interrupt: Signal,
}

impl Signals {
    fn take() -> Result<Self, String> {
        let take = |kind: SignalKind| {
            tokio::signal::unix::signal(kind).map_err(|e| format!("cannot watch the signals: {e}"))
        };
        Ok(Signals {
            hangup: take(SignalKind::hangup())?,
            terminate: take(SignalKind::terminate())?,
            interrupt: take(SignalKind::interrupt())?,
        })
    }
}

/// Resolves when the process is told to stop.
async fn stop_signal(terminate: &mut Signal, interrupt: &mut Signal) {
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

async fn run(path: PathBuf, config: ServerConfig) -> Result<(), String> {
    let Signals {
        mut hangup,
        mut terminate,
        mut interrupt,
    } = Signals::take()?;
    REGISTRY.register_collection(&API_METRICS);
    REGISTRY.register_collection(&REPLICA_METRICS);
    REGISTRY.register_collection(&CREATE_METRICS);
    REGISTRY.register_collection(&agentrun_cp_derived::metrics::DERIVED_METRICS);
    REGISTRY.register(&API_EVENTS);
    REGISTRY.register(&agentrun_cp_api::requests::REQUESTS);
    REGISTRY.register_collection(&API_REQUESTS);
    REGISTRY.register_collection(&agentrun_cp_placement::metrics::PLACEMENT_METRICS);
    REGISTRY.register(&agentrun_telemetry::LOG_EVENTS_DROPPED);
    REGISTRY.register(&agentrun_telemetry::AUDIT_EVENTS_DROPPED);
    agentrun_tls::register_metrics(&REGISTRY);
    let exporter = config
        .metrics
        .settings()
        .map_err(|e| format!("[metrics]: {e:?}"))?
        .map(|settings| Exporter::start(&REGISTRY, settings))
        .transpose()
        .map_err(|e| format!("the metrics export: {e:?}"))?;
    let identity = identity_of(&config)?;
    let settings = ConnectorSettings::default();
    let kept = ConnectorSettings {
        idle_timeout: KEPT_UNUSED,
        ..settings
    };
    let nodes = Arc::new(NodeTable::new());
    let addresses = config.node_addresses().map_err(|e| e.to_string())?;
    let rule = Arc::clone(&addresses.rule);
    let guard: Arc<dyn PeerGuard> = Arc::new(NodeGuard::new(
        addresses,
        &config.store.url,
        Arc::clone(&nodes),
    ));
    let guarded = || Some(Arc::clone(&guard));
    let hops = identity
        .as_ref()
        .map(|identity| PooledConnector::guarded(identity.clone(), kept, guarded()));
    let transport = Arc::new(HttpTransport::new(hops, settings.connect_timeout).guarded(
        Arc::clone(&guard),
        rule,
        settings.connect_timeout,
    ));
    let derived = match &config.redis {
        Some(redis) => {
            let derived_config = DerivedConfig {
                key_prefix: redis.key_prefix.clone(),
                deadline_ms: redis.deadline_ms,
                directory_ttl_secs: redis.directory_ttl_secs,
                directory_batch_max: config.api_server.directory_batch_max,
                directory_pending_max: config.api_server.directory_pending_max,
            };
            AnyBackend::Redis(
                agentrun_cp_derived::redis::RedisBackend::connect_in_background(
                    &redis.url,
                    &derived_config,
                )
                .map_err(|e| format!("redis: {e}"))?,
            )
        }
        None => AnyBackend::Alone(NoBackend),
    };
    let domain =
        DomainId::parse(&config.placement.domain).map_err(|e| format!("placement.domain: {e}"))?;
    let placement_settings = config
        .placement
        .settings()
        .map_err(|e| format!("placement: {e}"))?;
    let planner = PlannerSettings {
        max_starting_per_node: config.api_server.max_starting_per_node,
        min_free_disk_mib: config.api_server.min_free_disk_mib,
    };
    let grpc_identity = identity.clone();
    let facts = identity.clone().map(|identity| {
        let pool = PooledConnector::<tonic::body::Body>::guarded(identity, settings, guarded());
        Arc::new(TlsFactDialer::new(pool)) as Arc<dyn FactDialer>
    });
    let node_connections = config.placement.connector();
    let dials = guarded();
    let placer: agentrun_cp_api::server::PlacerFactory = Box::new(move |nodes, client| {
        let Some(identity) = grpc_identity else {
            tracing::warn!(
                "no [tls]: the placement channels cannot be dialed and no create is placed"
            );
            return Ok(Arc::new(NoPlacement) as Arc<dyn Placer>);
        };
        let pool = PooledConnector::<tonic::body::Body>::guarded(identity, node_connections, dials);
        let strays = Arc::new(StrayReaper::new(Arc::clone(nodes), Arc::clone(client))?);
        let worker = PlacementWorker::start(
            WorkerConfig {
                settings: placement_settings,
                planner,
                ..WorkerConfig::new(SchedulerInstanceId::new_v7(), domain)
            },
            WorkerParts {
                dialer: TlsDialer::new(pool),
                keyring: Arc::new(AdmittedTokens::new(Arc::clone(client))),
                membership: Arc::new(TableMembership::new(Arc::clone(nodes))),
                clock: Arc::new(WorkerClock),
                strays: Some(Arc::clone(&strays) as Arc<_>),
            },
        )
        .map_err(|source| {
            agentrun_cp_api::ApiError::config(format!("the placement worker: {source}"))
        })?;
        Ok(Arc::new(WorkerPlacer::new(worker, strays)) as Arc<dyn Placer>)
    });
    let listen = config.api.listen;
    let bounds = ConnectionBounds {
        connections: config.api.max_connections,
        per_address: match config.api.transport.as_str() {
            // Every client has the proxy's address.
            "trusted-proxy" => 0,
            _ => config.api.max_connections_per_address,
        },
    };
    listen::raise_descriptors(config.descriptors()).map_err(|e| e.to_string())?;
    let times = StopTimes {
        lame_duck: Duration::from_secs(config.api.lame_duck_secs),
        drain: Duration::from_secs(config.api.stop_drain_secs),
    };
    let mode = config.transport().map_err(|e| e.to_string())?;
    let internal = config.internal_listener().map_err(|e| e.to_string())?;
    let certificates = config.platform_certificates().map_err(|e| e.to_string())?;
    let boot = ApiServer::boot(
        config,
        Parts {
            transport,
            clock: Arc::new(SystemClock::new()),
            registry: &REGISTRY,
            secrets: Arc::new(FileSecrets),
            derived,
            facts,
            placer,
            nodes,
        },
    );
    let server = tokio::select! {
        booted = boot => booted.map_err(|e| format!("boot: {e:?}"))?,
        () = stop_signal(&mut terminate, &mut interrupt) => {
            tracing::info!("stopped during the boot");
            return Ok(());
        }
    };
    tokio::spawn(agentrun_tls::keep_identities(std::future::pending()));
    let mut tasks = server.spawn_tasks();
    let reloader = Arc::clone(&server);
    // A `SIGHUP` that came during the boot is waiting here.
    tokio::spawn(async move {
        while hangup.recv().await.is_some() {
            match ServerConfig::load(&path) {
                Ok(config) => {
                    if reloader.reload(config).await.is_ok() {
                        tracing::info!("reloaded");
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "the reload's configuration is refused")
                }
            }
        }
    });
    let bind = async |listen, mode, certificates| {
        let settings = ListenerSettings::new(mode, certificates);
        HopListener::bind(listen, settings, identity.clone())
            .await
            .map_err(|e| format!("cannot listen on {listen}: {e}"))
    };
    // Tenants reach this one, and have no certificate.
    let public = bind(listen, mode, PeerCertificates::WherePresented).await?;
    let stop = Stop::default();
    let mut servings = vec![match &internal {
        Some(_) => (public, server.router_of(Served::Public)),
        None => (public, server.router()),
    }];
    if let Some(own) = internal {
        let certificates = match certificates {
            true => PeerCertificates::Required,
            false => PeerCertificates::WherePresented,
        };
        let listener = bind(own.listen, own.transport, certificates).await?;
        servings.push((listener, server.router_of(Served::Internal)));
        tracing::info!(listen = %own.listen, "serving the internal routes");
    }
    tracing::info!(%listen, "serving");
    // The first that fails ends the replica.
    let serving = futures_util::future::try_join_all(
        servings
            .into_iter()
            .map(|(listener, router)| listen::serve(listener, router, bounds, stop.clone())),
    );
    let serving = async { serving.await.map(drop) };
    let mut serving = std::pin::pin!(serving);
    let mut lost = None;
    let served = tokio::select! {
        ended = &mut serving => Some(ended),
        () = stop_signal(&mut terminate, &mut interrupt) => None,
        ended = tasks.ended() => {
            tracing::error!(task = ended.task, why = %ended.why, "the replica cannot serve on: stopping");
            lost = Some(ended);
            None
        }
    };
    let served = match served {
        Some(ended) => ended,
        None => {
            tracing::info!(
                lame_duck_secs = times.lame_duck.as_secs(),
                drain_secs = times.drain.as_secs(),
                "stopping: not ready any more"
            );
            server.stops();
            stop.leaving.cancel();
            let again = async { stop_signal(&mut terminate, &mut interrupt).await };
            stops(serving, times, again, &stop).await
        }
    };
    if !server.settles(STOP_SETTLE).await {
        tracing::warn!("a sandbox that no client was told of may be left: it runs until its TTL");
    }
    // The other replicas learn of the last requests from what this one still has to send.
    tasks.stop().await;
    server.close_audit();
    agentrun_telemetry::finish_export(exporter);
    served.map_err(|e| format!("the listener failed: {e}"))?;
    match lost {
        // Its supervisor starts the process again, with every task running.
        Some(ended) => Err(ended.to_string()),
        None => Ok(()),
    }
}

/// The bounds of a stop's first two steps.
#[derive(Clone, Copy)]
struct StopTimes {
    lame_duck: Duration,
    drain: Duration,
}

/// Serves on for the lame duck: the balancers read that the replica is not ready and send no new
/// connection by the time it accepts none. Then it finishes the requests that are open, for the
/// drain at most, and cuts the rest. `now` ends both waits.
async fn stops(
    mut serving: Pin<&mut impl Future<Output = io::Result<()>>>,
    times: StopTimes,
    now: impl Future<Output = ()>,
    stop: &Stop,
) -> io::Result<()> {
    let mut now = std::pin::pin!(now);
    let hurried = tokio::select! {
        ended = &mut serving => return ended,
        () = tokio::time::sleep(times.lame_duck) => false,
        () = &mut now => true,
    };
    tracing::info!("stopping: no connection is accepted");
    stop.finish.cancel();
    if !hurried {
        tokio::select! {
            ended = &mut serving => return ended,
            () = tokio::time::sleep(times.drain) => {}
            () = now => {}
        }
    }
    stop.cut.cancel();
    tracing::warn!("stopping: requests that still ran are cut");
    tokio::time::timeout(STOP_CUT, serving)
        .await
        .unwrap_or(Ok(()))
}
