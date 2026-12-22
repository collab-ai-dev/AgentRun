//! `agentrun-api-server`: one API server replica. It reads its configuration and secrets, boots
//! from the control store (or its boot snapshot), serves every route on one listener, and reloads
//! its tenants, credentials and nodes on `SIGHUP`. `--check` validates a configuration file and
//! exits.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::metrics::{API_EVENTS, API_METRICS, API_REQUESTS, REPLICA_METRICS};
use agentrun_cp_api::placement::{
    AdmittedTokens, NoPlacement, Placer, TableMembership, WorkerPlacer,
};
use agentrun_cp_api::server::{ApiServer, FileSecrets, Parts};
use agentrun_cp_api::transport::HttpTransport;
use agentrun_cp_derived::{DerivedConfig, MemoryBackend};
use agentrun_cp_placement::client::TlsDialer;
use agentrun_cp_placement::planner::PlannerSettings;
use agentrun_cp_placement::worker::{
    PlacementWorker, SystemClock as WorkerClock, WorkerConfig, WorkerParts,
};
use agentrun_identity::SchedulerInstanceId;
use agentrun_metrics::{Exporter, Registry};
use agentrun_scheduling::{DomainId, PlacementSettings};
use agentrun_tls::{
    ConnectorSettings, HopIdentity, HopListener, IdentityFiles, ListenerSettings, PeerCertificates,
    PooledConnector,
};
use clap::Parser;

/// One API server replica.
#[derive(Debug, Parser)]
#[command(name = "agentrun-api-server", version)]
struct Flags {
    /// The configuration file.
    #[arg(long, default_value = "/etc/agentrun/api-server.toml")]
    config: PathBuf,
    /// Validates the configuration file and exits.
    #[arg(long)]
    check: bool,
}

static REGISTRY: Registry = Registry::new();

/// How long a stopping replica lets the requests in flight end before it cuts them.
const STOP_DRAIN: Duration = Duration::from_secs(10);

/// How long the exit waits for blocking calls that still run.
const STOP_BLOCKING: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    let flags = Flags::parse();
    let config = match ServerConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-api-server: {error}");
            return ExitCode::FAILURE;
        }
    };
    if flags.check {
        println!("{}: valid", flags.config.display());
        return ExitCode::SUCCESS;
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

async fn stop_signal() {
    let interrupt = tokio::signal::ctrl_c();
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = interrupt => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = interrupt.await;
        }
    }
}

async fn run(path: PathBuf, config: ServerConfig) -> Result<(), String> {
    REGISTRY.register_collection(&API_METRICS);
    REGISTRY.register_collection(&REPLICA_METRICS);
    REGISTRY.register(&API_EVENTS);
    REGISTRY.register_collection(&API_REQUESTS);
    REGISTRY.register_collection(&agentrun_cp_placement::metrics::PLACEMENT_METRICS);
    REGISTRY.register(&agentrun_telemetry::LOG_EVENTS_DROPPED);
    let exporter = config
        .metrics
        .settings()
        .map_err(|e| format!("[metrics]: {e:?}"))?
        .map(|settings| Exporter::start(&REGISTRY, settings))
        .transpose()
        .map_err(|e| format!("the metrics export: {e:?}"))?;
    let identity = match &config.tls {
        Some(tls) => Some(
            HopIdentity::load(&IdentityFiles {
                certificate: tls.certificate_file.clone(),
                key: tls.key_file.clone(),
                ca: tls.ca_file.clone(),
            })
            .map_err(|e| format!("the transport identity: {e}"))?,
        ),
        None => None,
    };
    let settings = ConnectorSettings::default();
    let transport = Arc::new(HttpTransport::new(
        identity
            .as_ref()
            .map(|identity| PooledConnector::new(identity.clone(), settings)),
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
        None => AnyBackend::Memory(MemoryBackend::default()),
    };
    let domain =
        DomainId::parse(&config.placement.domain).map_err(|e| format!("placement.domain: {e}"))?;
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
    .map_err(|e| format!("placement: {e}"))?;
    let planner = PlannerSettings {
        max_starting_per_node: config.api_server.max_starting_per_node,
        min_free_disk_mib: config.api_server.min_free_disk_mib,
    };
    let grpc_identity = identity.clone();
    let node_connections = config.placement.connector();
    let placer: agentrun_cp_api::server::PlacerFactory = Box::new(move |nodes, client| {
        let Some(identity) = grpc_identity else {
            tracing::warn!(
                "no [tls]: the placement channels cannot be dialed and no create is placed"
            );
            return Ok(Arc::new(NoPlacement) as Arc<dyn Placer>);
        };
        let pool = PooledConnector::<tonic::body::Body>::new(identity, node_connections);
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
                strays: Some(Arc::new(agentrun_cp_api::placement::StrayReaper::new(
                    Arc::clone(nodes),
                    Arc::clone(client),
                )?)),
            },
        )
        .map_err(|source| {
            agentrun_cp_api::ApiError::config(format!("the placement worker: {source}"))
        })?;
        Ok(Arc::new(WorkerPlacer::new(worker)) as Arc<dyn Placer>)
    });
    let listen = config.api.listen;
    let mode = config.transport().map_err(|e| e.to_string())?;
    let server = ApiServer::boot(
        config,
        Parts {
            transport,
            clock: Arc::new(SystemClock::new()),
            registry: &REGISTRY,
            secrets: Arc::new(FileSecrets),
            derived,
            placer,
        },
    )
    .await
    .map_err(|e| format!("boot: {e:?}"))?;
    let _tasks = server.spawn_tasks();
    let reloader = Arc::clone(&server);
    tokio::spawn(async move {
        let Ok(mut hangup) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
        else {
            tracing::warn!("SIGHUP cannot be watched: reloads are off");
            return;
        };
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
    let listener = HopListener::bind(
        listen,
        ListenerSettings::new(mode, PeerCertificates::WherePresented),
        identity,
    )
    .await
    .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    tracing::info!(%listen, "serving");
    let stop = Arc::new(tokio::sync::Notify::new());
    let stopped = Arc::clone(&stop);
    let serving = axum::serve(listener, server.router())
        .with_graceful_shutdown(async move { stopped.notified().await });
    let mut serving = std::pin::pin!(serving.into_future());
    let served = tokio::select! {
        ended = &mut serving => ended,
        () = stop_signal() => {
            tracing::info!(drain_secs = STOP_DRAIN.as_secs(), "stopping: no connection is accepted");
            stop.notify_one();
            tokio::time::timeout(STOP_DRAIN, serving)
                .await
                .unwrap_or_else(|_| {
                    tracing::warn!("requests still ran at the end of the drain");
                    Ok(())
                })
        }
    };
    agentrun_telemetry::finish_export(exporter);
    served.map_err(|e| format!("the listener failed: {e}"))
}
