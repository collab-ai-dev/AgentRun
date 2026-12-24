//! `agentrun-store`: the control store's replica. It opens the database, holds its layout, and
//! serves the store API until it is told to stop. `--check` checks the flags and the files they
//! name (the connection string and the role tokens) and exits without opening the database.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_store::backend::SystemClock;
use agentrun_cp_store::config::{self, BackendSettings, DatabaseFlags, MetricsFlags};
use agentrun_cp_store::http::{self, AppState, Tokens};
use agentrun_cp_store::logic::Limits;
use agentrun_cp_store::metrics::METRICS;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_metrics::{Exporter, Registry};
use clap::Parser;

/// The control store.
#[derive(Debug, Parser)]
#[command(name = "agentrun-store", version)]
struct Flags {
    /// Where the store API listens.
    #[arg(long, default_value = "127.0.0.1:2671")]
    listen: SocketAddr,
    /// The database.
    #[command(flatten)]
    database: DatabaseFlags,
    /// The replicas that serve the database.
    #[arg(long, default_value_t = 1)]
    replicas: usize,
    /// Calls that run at once.
    #[arg(long, default_value_t = 16)]
    call_threads: usize,
    /// Calls that wait for a thread.
    #[arg(long, default_value_t = 4096)]
    call_queue: usize,
    /// The open operations a tenant may hold of the kinds it asks for itself (pauses, forks,
    /// publications, startup and toolkit builds).
    #[arg(long, default_value_t = 256, value_parser = clap::value_parser!(i64).range(1..=1024))]
    max_open_operations: i64,
    /// The API server role's token file.
    #[arg(long)]
    api_server_token_file: PathBuf,
    /// The admin worker role's token file.
    #[arg(long)]
    admin_worker_token_file: PathBuf,
    /// The collector role's token file.
    #[arg(long)]
    collector_token_file: PathBuf,
    /// The scraper role's token file.
    #[arg(long)]
    scraper_token_file: PathBuf,
    /// The files the metrics are written to.
    #[command(flatten)]
    metrics: MetricsFlags,
    /// Logs as JSON lines.
    #[arg(long)]
    log_json: bool,
    /// Checks the flags and the files they name, then exits without opening the database.
    #[arg(long)]
    check: bool,
}

static REGISTRY: Registry = Registry::new();

fn settings(flags: &Flags) -> Result<BackendSettings, String> {
    flags
        .database
        .settings(flags.call_threads, flags.replicas)
        .map_err(|e| e.to_string())
}

fn tokens(flags: &Flags) -> Result<Tokens, String> {
    let read = |p: &PathBuf| config::read_secret(p).map_err(|e| e.to_string());
    Tokens::new(
        read(&flags.api_server_token_file)?,
        read(&flags.admin_worker_token_file)?,
        read(&flags.collector_token_file)?,
        read(&flags.scraper_token_file)?,
    )
    .map_err(|e| e.to_string())
}

async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(s) => s,
                Err(_) => {
                    let _ = interrupt.await;
                    return;
                }
            };
        tokio::select! {
            _ = interrupt => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = interrupt.await;
    }
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if flags.check {
        let checked = settings(&flags)
            .and_then(|_| tokens(&flags))
            .and_then(|_| flags.metrics.export().map_err(|e| e.to_string()));
        return match checked {
            Ok(_) => {
                println!("agentrun-store: valid");
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("agentrun-store: {message}");
                ExitCode::FAILURE
            }
        };
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    if flags.log_json {
        tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(flags.call_threads.max(1) + 4)
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            tracing::error!(error = %e, "cannot start the runtime");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve(flags)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(flags: Flags) -> Result<(), String> {
    let settings = settings(&flags)?;
    let tokens = tokens(&flags)?;
    let bounds = CallBounds {
        call_threads: flags.call_threads,
        call_queue: flags.call_queue,
    };
    let limits = Limits {
        max_open_operations: flags.max_open_operations,
    };
    let db = tokio::task::spawn_blocking(move || config::open(&settings, Arc::new(SystemClock)))
        .await
        .map_err(|e| format!("the open of the database ended: {e}"))?
        .map_err(|e| format!("cannot open the database: {e:?}"))?;
    tracing::info!(backend = db.backend(), "the database is open at its layout");
    REGISTRY.register_collection(&METRICS);
    let exporter = flags
        .metrics
        .export()
        .map_err(|e| e.to_string())?
        .map(|settings| Exporter::start(&REGISTRY, settings))
        .transpose()
        .map_err(|e| format!("the metrics export: {e:?}"))?;
    let state = AppState {
        store: Store::with_limits(db, bounds, limits),
        tokens: Arc::new(tokens),
        registry: &REGISTRY,
    };
    let listener = tokio::net::TcpListener::bind(flags.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", flags.listen))?;
    tracing::info!(listen = %flags.listen, "serving the store API");
    let served = axum::serve(listener, http::router(state))
        .with_graceful_shutdown(shutdown())
        .await;
    agentrun_telemetry::finish_export(exporter);
    served.map_err(|e| format!("the server failed: {e}"))
}
