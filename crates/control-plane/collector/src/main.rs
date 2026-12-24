//! `agentrun-collector`: the only process that deletes from a durable origin. It reads its file,
//! claims its origin's tenure each round and runs the condemnation protocol until it is told to
//! stop; `--once` runs one round, `--check` checks the file and reads no secret.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_collector::{
    Collector, CollectorConfig, HttpCaller, HttpNodes, HttpStore, METRICS, NodeTokens, SystemClock,
};
use agentrun_identity::ProcessEpoch;
use agentrun_metrics::Registry;
use agentrun_origin::{ClientSettings, Origin, OriginClient};
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener};
use agentrun_tls::HopIdentity;
use clap::Parser;
use tokio::sync::watch;

/// The environment variable of the collector role's store token.
const STORE_TOKEN_VARIABLE: &str = "SANDBOX_STORE_TOKEN";
/// The environment variable of the node control tokens: each node's own, as `node_id=token`
/// entries separated by whitespace.
const NODE_TOKEN_VARIABLE: &str = "SANDBOX_NODE_CONTROL_TOKEN";

static REGISTRY: Registry = Registry::new();

/// The collector.
#[derive(Debug, Parser)]
#[command(name = "agentrun-collector", version)]
struct Flags {
    /// The configuration file.
    #[arg(long, default_value = "/etc/agentrun-cp/collector.toml")]
    config: PathBuf,
    /// Check the configuration and exit; reads no secret.
    #[arg(long)]
    check: bool,
    /// This collector's name in its origin's tenure; required to run.
    #[arg(long)]
    worker_id: Option<String>,
    /// Run one round and exit.
    #[arg(long)]
    once: bool,
    /// Where the metrics are served; overrides `[metrics] listen`.
    #[arg(long)]
    metrics_listen: Option<SocketAddr>,
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let config = match CollectorConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-collector: {error}\n{error:?}");
            return ExitCode::FAILURE;
        }
    };
    if flags.check {
        println!(
            "agentrun-collector: {} is valid (origin {}, mode {})",
            flags.config.display(),
            config.origin.id(),
            config.collector.mode
        );
        return ExitCode::SUCCESS;
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(error) => {
            eprintln!("agentrun-collector: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _logs = match agentrun_telemetry::init(
        "agentrun-collector",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("agentrun-collector: {error}");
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
    match runtime.block_on(run(flags, config)) {
        Ok(code) => code,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn token(variable: &'static str) -> Result<String, String> {
    let value = std::env::var(variable).map_err(|_| format!("{variable} is not set"))?;
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("{variable} is empty"));
    }
    Ok(value.to_owned())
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

async fn run(flags: Flags, config: CollectorConfig) -> Result<ExitCode, String> {
    let worker_id = flags
        .worker_id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .ok_or("--worker-id is required to run")?;
    let store_token = token(STORE_TOKEN_VARIABLE)?;
    let node_tokens = NodeTokens::parse(&token(NODE_TOKEN_VARIABLE)?)
        .map_err(|e| format!("{NODE_TOKEN_VARIABLE}: {e}"))?;
    // One secret is one identity: no node holds the token the collector presents to the store.
    if node_tokens.holds(&store_token) {
        return Err(format!(
            "{STORE_TOKEN_VARIABLE} is also a node's control token"
        ));
    }
    let identity = match &config.tls {
        Some(tls) => Some(
            HopIdentity::load(&tls.files())
                .map_err(|e| format!("the transport identity does not load: {e}"))?,
        ),
        None => None,
    };
    let settings = config.collector;
    let caller = Arc::new(HttpCaller::new(identity, settings.call_timeout()));
    let store = Arc::new(HttpStore::new(
        Arc::clone(&caller),
        &config.store_url,
        store_token,
    ));
    let nodes = Arc::new(HttpNodes::new(caller, node_tokens));
    let client = OriginClient::new(ClientSettings::default())
        .map_err(|e| format!("cannot build the origin client: {e}"))?;
    let origin = Origin::open(&config.origin, &client)
        .map_err(|e| format!("cannot open the origin {}: {e}", config.origin.id()))?;

    REGISTRY.register_collection(&METRICS);
    REGISTRY.register_collection(&agentrun_origin::METRICS);
    agentrun_tls::register_metrics(&REGISTRY);
    tokio::spawn(agentrun_tls::keep_identities(std::future::pending()));
    let (stop_tx, mut stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        stop_signal().await;
        let _ = stop_tx.send(true);
    });
    let listen = flags.metrics_listen.unwrap_or(config.metrics.listen);
    let listener = MetricsListener::bind(MetricsAddress::Tcp(listen), &REGISTRY)
        .await
        .map_err(|e| format!("cannot serve metrics on {listen}: {e}"))?;
    let mut metrics_stop = stop_rx.clone();
    tokio::spawn(async move {
        let stopped = async move {
            let _ = metrics_stop.wait_for(|stop| *stop).await;
        };
        if let Err(error) = listener.serve(stopped).await {
            tracing::error!(error = %error, "the metrics listener failed");
        }
    });

    let holder = format!("{worker_id}/{}", ProcessEpoch::new_v7());
    let collector = Collector::new(
        holder,
        settings,
        origin,
        store,
        nodes,
        Arc::new(SystemClock),
    );
    tracing::info!(
        holder = collector.holder(),
        origin = config.origin.id(),
        mode = %settings.mode,
        interval_secs = settings.interval_secs,
        "collecting"
    );
    loop {
        let round = tokio::select! {
            round = collector.round() => round,
            _ = stop_rx.wait_for(|stop| *stop) => {
                tracing::info!("stopped during a round");
                return Ok(ExitCode::SUCCESS);
            }
        };
        let failed = match &round {
            Ok(report) => {
                tracing::info!(
                    outcome = ?report.outcome,
                    fence = ?report.fence,
                    condemnation = ?report.condemnation,
                    candidates = report.candidates,
                    doomed = report.doomed,
                    deleted = report.deleted,
                    gave_up = ?report.gave_up,
                    told = ?report.told,
                    "round"
                );
                false
            }
            Err(error) => {
                tracing::warn!(error = %error, stack = ?error, "the round failed");
                true
            }
        };
        if flags.once {
            return Ok(if failed {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            });
        }
        tokio::select! {
            _ = tokio::time::sleep(settings.interval()) => {}
            _ = stop_rx.wait_for(|stop| *stop) => {
                tracing::info!("stopped");
                return Ok(ExitCode::SUCCESS);
            }
        }
    }
}
