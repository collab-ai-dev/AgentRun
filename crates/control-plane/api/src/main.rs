//! `agentrun-api-server`: one API server replica. It reads its configuration and secrets, boots
//! from the control store (or its boot snapshot), serves every route on one listener, and reloads
//! its tenants, credentials and nodes on `SIGHUP`. `--check` validates a configuration file and
//! exits.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::metrics::{API_EVENTS, API_METRICS, API_REQUESTS};
use agentrun_cp_api::placement::{
    AdmittedTokens, NoPlacement, Placer, TableMembership, WorkerPlacer,
};
use agentrun_cp_api::server::{ApiServer, FileSecrets, Parts};
use agentrun_cp_api::transport::HttpTransport;
use agentrun_cp_derived::{DerivedConfig, MemoryBackend};
use agentrun_cp_placement::client::TlsDialer;
use agentrun_cp_placement::worker::{
    PlacementWorker, SystemClock as WorkerClock, WorkerConfig, WorkerParts,
};
use agentrun_identity::SchedulerInstanceId;
use agentrun_metrics::Registry;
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
    match runtime.block_on(run(flags.config, config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(path: PathBuf, config: ServerConfig) -> Result<(), String> {
    REGISTRY.register_collection(&API_METRICS);
    REGISTRY.register(&API_EVENTS);
    REGISTRY.register_collection(&API_REQUESTS);
    REGISTRY.register_collection(&agentrun_cp_placement::metrics::PLACEMENT_METRICS);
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
    let grpc_identity = identity.clone();
    let placer: agentrun_cp_api::server::PlacerFactory = Box::new(move |nodes, client| {
        let Some(identity) = grpc_identity else {
            tracing::warn!(
                "no [tls]: the placement channels cannot be dialed and no create is placed"
            );
            return Ok(Arc::new(NoPlacement) as Arc<dyn Placer>);
        };
        let pool =
            PooledConnector::<tonic::body::Body>::new(identity, ConnectorSettings::default());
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
    axum::serve(listener, server.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| format!("the listener failed: {e}"))
}
