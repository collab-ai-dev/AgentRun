//! `agentrun-ingress`: the public ingress. It reads its file, loads its keys, serves the public
//! listener and the metrics listener, and on a stop drains: admission closes, relays finish for
//! the drain time, then what is left ends. `--check` checks the file and reads no secret.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_dp_ingress::{
    ApiClient, Drain, IngressConfig, IngressSettings, LookupSettings, NodeTableFile, OwnerClients,
    OwnerLookup, PublicIngress, TrustedProxies, register_metrics, serve,
};
use agentrun_metrics::{Exporter, Registry};
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener};
use agentrun_ticket::{ForwardingKey, OfflineVerifier};
use agentrun_tls::{HopIdentity, read_secret_file};
use clap::Parser;
use tokio::sync::watch;

static REGISTRY: Registry = Registry::new();

/// The public ingress.
#[derive(Debug, Parser)]
#[command(name = "agentrun-ingress", version)]
struct Flags {
    /// The configuration file.
    #[arg(long, default_value = "/etc/agentrun-ingress/ingress.toml")]
    config: PathBuf,
    /// Check the configuration and exit; reads no secret.
    #[arg(long)]
    check: bool,
    /// Where the metrics are served: never the public listener.
    #[arg(long, default_value = "127.0.0.1:2681")]
    metrics_listen: SocketAddr,
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let config = match IngressConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-ingress: {error}\n{error:?}");
            return ExitCode::FAILURE;
        }
    };
    if flags.check {
        println!("agentrun-ingress: {} is valid", flags.config.display());
        return ExitCode::SUCCESS;
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(error) => {
            eprintln!("agentrun-ingress: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _logs = match agentrun_telemetry::init(
        "agentrun-ingress",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("agentrun-ingress: {error}");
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

fn secret_text(path: &std::path::Path) -> Result<String, String> {
    let bytes = read_secret_file(path).map_err(|e| format!("{e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not text", path.display()))?;
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    Ok(text.to_owned())
}

async fn run(flags: Flags, config: IngressConfig) -> Result<(), String> {
    let keys = config.key_set().map_err(|e| e.to_string())?;
    let verifier = OfflineVerifier::new(keys, config.clock_skew_secs);
    let forwarding = ForwardingKey::from_key_text(&secret_text(&config.metadata_key_file)?)
        .map_err(|e| format!("the forwarding key is refused: {e}"))?;
    let token = secret_text(&config.control_plane.service_token_file)?;
    let identity = match &config.tls {
        Some(tls) => Some(
            HopIdentity::load(&tls.files())
                .map_err(|e| format!("the transport identity does not load: {e}"))?,
        ),
        None => None,
    };
    let cp = &config.control_plane;
    let api = Arc::new(ApiClient::new(
        cp.endpoints.clone(),
        token,
        Duration::from_millis(cp.lookup_timeout_ms),
        identity.clone(),
    ));
    let table_file = NodeTableFile::new(cp.node_table_file.clone());
    let owners = Arc::new(OwnerLookup::new(
        api,
        LookupSettings {
            route_cache_entries: cp.route_cache_entries,
            refresh_period: Duration::from_secs(cp.node_table_refresh_secs),
            unknown_tag_refresh: Duration::from_millis(cp.unknown_tag_refresh_ms),
        },
        table_file.load(),
    ));
    let drain = Drain::new();
    let ingress = Arc::new(PublicIngress::new(
        IngressSettings {
            scheme: config.scheme().map_err(|e| e.to_string())?,
            sdk_domain: config.sdk_domain.clone(),
            head_bounds: config.head_bounds(),
            max_connections: config.max_connections,
            connection: config.connection_bounds(),
        },
        verifier,
        forwarding,
        TrustedProxies::new(config.trusted_proxies().map_err(|e| e.to_string())?),
        Arc::clone(&owners),
        OwnerClients::new(identity, config.owner_connect_timeout()),
        Arc::clone(&drain),
    ));

    register_metrics(&REGISTRY);
    let exporter = config
        .metrics
        .settings()
        .map_err(|e| format!("[metrics]: {e:?}"))?
        .map(|settings| Exporter::start(&REGISTRY, settings))
        .transpose()
        .map_err(|e| format!("the metrics export: {e:?}"))?;
    let (stop_tx, stop_rx) = watch::channel(false);
    let metrics = MetricsListener::bind(MetricsAddress::Tcp(flags.metrics_listen), &REGISTRY)
        .await
        .map_err(|e| format!("cannot serve metrics on {}: {e}", flags.metrics_listen))?;
    let mut metrics_stop = stop_rx.clone();
    let metrics_task = tokio::spawn(async move {
        let stopped = async move {
            let _ = metrics_stop.wait_for(|stop| *stop).await;
        };
        if let Err(error) = metrics.serve(stopped).await {
            tracing::error!(error = %error, "the metrics listener failed");
        }
    });
    let refresh = tokio::spawn(Arc::clone(&owners).run_refresh(stop_rx.clone()));
    let kept = tokio::spawn(table_file.keep(owners.tables(), stop_rx.clone()));
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", config.listen))?;
    tracing::info!(listen = %config.listen, ready = owners.ready(), "serving the public ingress");
    let serving = tokio::spawn(serve(listener, Arc::clone(&ingress)));

    stop_signal().await;
    tracing::info!(
        drain_secs = config.drain_secs,
        "stopping: admission is closed"
    );
    let stopped = drain.stop(config.drain()).await;
    tracing::info!(ended = stopped.ended, left = stopped.left, "stopped");
    let _ = stop_tx.send(true);
    let _ = serving.await;
    let _ = refresh.await;
    let _ = kept.await;
    let _ = metrics_task.await;
    agentrun_telemetry::finish_export(exporter);
    Ok(())
}
