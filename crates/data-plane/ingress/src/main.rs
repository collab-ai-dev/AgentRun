//! `agentrun-ingress`: the public ingress. It reads its file, loads its keys, serves the public
//! listener and the metrics listener, reads the file and its secrets again at `SIGHUP`, and on a stop
//! drains: it says that it is not ready and serves on for a moment, admission closes, relays finish,
//! then what is left ends. `--check` checks the file and reads no secret.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_dp_ingress::{
    Drain, IngressConfig, NodeTableFile, Reloader, check_descriptors, count_descriptors,
    descriptors_needed, raise_descriptors, register_metrics, serve,
};
use agentrun_metrics::{Exporter, Registry};
use agentrun_secret_file::install_secrets;
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAccess, MetricsAddress, MetricsListener};
use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;

static REGISTRY: Registry = Registry::new();

/// How long the process waits for its own tasks after the last connection ended.
const TAIL: Duration = Duration::from_secs(1);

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
    /// Copy the secrets of a mounted Secret into `--into` as files this process takes, and exit;
    /// reads no configuration. For the init container of a pod.
    #[arg(long, value_name = "DIR", requires = "into")]
    install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    into: Option<PathBuf>,
    /// Where the metrics are served: never the public listener.
    #[arg(long, default_value = "127.0.0.1:2681")]
    metrics_listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens, one a line. A metrics listener that other
    /// hosts reach needs it, or --metrics-open.
    #[arg(long)]
    metrics_token_file: Option<PathBuf>,
    /// The metrics are for whoever reaches the listener.
    #[arg(long, conflicts_with = "metrics_token_file")]
    metrics_open: bool,
}

impl Flags {
    /// Who may read the metrics.
    fn metrics_access(&self) -> MetricsAccess {
        MetricsAccess {
            token_file: self.metrics_token_file.clone(),
            is_open: self.metrics_open,
        }
    }
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        return match install_secrets(from, into) {
            Ok(names) => {
                println!("agentrun-ingress: installed {}", names.join(", "));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-ingress: {error}\n{error:?}");
                ExitCode::FAILURE
            }
        };
    }
    let config = match IngressConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-ingress: {error}\n{error:?}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = flags.metrics_access().check(flags.metrics_listen) {
        eprintln!("agentrun-ingress: {error}");
        return ExitCode::FAILURE;
    }
    let descriptors = descriptors_needed(config.max_client_connections, config.max_connections);
    if flags.check {
        // The limit of a service is its unit's, not that of the shell that checks its file.
        if let Err(error) = check_descriptors(descriptors) {
            eprintln!("agentrun-ingress: warning: here {error}");
        }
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
    if let Err(error) = raise_descriptors(descriptors) {
        tracing::error!("{error}");
        return ExitCode::FAILURE;
    }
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

/// The signals that stop the process. They are caught from here on, also a second one.
struct Signals {
    interrupt: Signal,
    terminate: Signal,
}

impl Signals {
    fn catch() -> std::io::Result<Self> {
        Ok(Signals {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

async fn run(flags: Flags, config: IngressConfig) -> Result<(), String> {
    // Caught before anything is read, so that a reload asked for early is not lost and ends nothing.
    let hangup = signal(SignalKind::hangup()).map_err(|e| format!("cannot catch signals: {e}"))?;
    let table_file = NodeTableFile::new(config.control_plane.node_table_file.clone());
    let (listen, metrics) = (config.listen, config.metrics.settings());
    let metrics_access = flags.metrics_access();
    let drain = Drain::new();
    let reloader = Reloader::start(flags.config, config, table_file.load(), Arc::clone(&drain))
        .map_err(|e| format!("{e}\n{e:?}"))?;
    let ingress = Arc::clone(reloader.ingress());
    let owners = Arc::clone(ingress.owners());

    register_metrics(&REGISTRY);
    let exporter = metrics
        .map_err(|e| format!("[metrics]: {e:?}"))?
        .map(|settings| Exporter::start(&REGISTRY, settings))
        .transpose()
        .map_err(|e| format!("the metrics export: {e:?}"))?;
    let (stop_tx, stop_rx) = watch::channel(false);
    let address = MetricsAddress::Tcp(flags.metrics_listen);
    let metrics = MetricsListener::bind(address, &metrics_access, &REGISTRY)
        .await
        .map_err(|e| format!("cannot serve metrics on {}: {e}", flags.metrics_listen))?;
    let mut metrics_stop = stop_rx.clone();
    let metrics_task = tokio::spawn(async move {
        let stopped = async move {
            let _ = metrics_stop.wait_for(|stop| *stop).await;
        };
        metrics.serve(stopped).await;
    });
    let counted = tokio::spawn(count_descriptors(drain.streams().clone()));
    let refresh = tokio::spawn(Arc::clone(&owners).run_refresh(stop_rx.clone()));
    let kept = tokio::spawn(table_file.keep(owners.tables(), stop_rx.clone()));
    let mut keeper_stop = stop_rx.clone();
    let renewing = tokio::spawn(agentrun_tls::keep_identities(async move {
        let _ = keeper_stop.wait_for(|stop| *stop).await;
    }));
    let reloading = tokio::spawn(reloader.run(hangup, stop_rx.clone()));
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    let mut signals = Signals::catch().map_err(|e| format!("cannot catch signals: {e}"))?;
    tracing::info!(%listen, ready = owners.ready(), "serving the public ingress");
    let serving = tokio::spawn(serve(listener, Arc::clone(&ingress)));

    signals.next().await;
    let bounds = ingress.live().stop;
    tracing::info!(?bounds, "stopping");
    let stopped = drain.stop(bounds, signals.next()).await;
    tracing::info!(ended = stopped.ended, left = stopped.left, "stopped");
    let _ = stop_tx.send(true);
    // A collector that keeps its connection must not keep the process.
    let tail = async {
        tokio::join!(
            serving,
            refresh,
            kept,
            counted,
            renewing,
            reloading,
            metrics_task
        )
    };
    if tokio::time::timeout(TAIL, tail).await.is_err() {
        tracing::warn!("a task did not end with the process");
    }
    agentrun_telemetry::finish_export(exporter);
    Ok(())
}
