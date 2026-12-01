//! `agentrun-store`: the control store's replica. It opens the database, holds its layout, and
//! serves the store API until it is told to stop.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_store::backend::SystemClock;
use agentrun_cp_store::backend::postgres::{PostgresSettings, Transport};
use agentrun_cp_store::config::{self, BackendSettings};
use agentrun_cp_store::http::{self, AppState, Tokens};
use agentrun_cp_store::metrics::METRICS;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_metrics::Registry;
use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum BackendKind {
    Sqlite,
    Postgres,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum TransportKind {
    Tls,
    LoopbackCleartext,
    TrustedProxy,
}

/// The control store.
#[derive(Debug, Parser)]
#[command(name = "agentrun-store", version)]
struct Flags {
    /// Where the store API listens.
    #[arg(long, default_value = "127.0.0.1:2671")]
    listen: SocketAddr,
    /// The database backend.
    #[arg(long, value_enum)]
    backend: BackendKind,
    /// The SQLite database file.
    #[arg(long)]
    sqlite_path: Option<PathBuf>,
    /// A file, readable only by its owner, that holds the PostgreSQL connection string.
    #[arg(long)]
    postgres_url_file: Option<PathBuf>,
    /// How the store reaches PostgreSQL.
    #[arg(long, value_enum, default_value = "tls")]
    postgres_transport: TransportKind,
    /// The CA file a `tls` transport checks the server against.
    #[arg(long)]
    postgres_ca_file: Option<PathBuf>,
    /// The schema the store's tables live in.
    #[arg(long, default_value = "agentrun")]
    postgres_schema: String,
    /// The replicas that serve the database.
    #[arg(long, default_value_t = 1)]
    replicas: usize,
    /// Calls that run at once.
    #[arg(long, default_value_t = 16)]
    call_threads: usize,
    /// Calls that wait for a thread.
    #[arg(long, default_value_t = 4096)]
    call_queue: usize,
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
    /// Logs as JSON lines.
    #[arg(long)]
    log_json: bool,
}

static REGISTRY: Registry = Registry::new();

fn settings(flags: &Flags) -> Result<BackendSettings, String> {
    match flags.backend {
        BackendKind::Sqlite => {
            let path = flags
                .sqlite_path
                .clone()
                .ok_or("--sqlite-path is required with --backend sqlite")?;
            Ok(BackendSettings::Sqlite { path })
        }
        BackendKind::Postgres => {
            let url_file = flags
                .postgres_url_file
                .as_ref()
                .ok_or("--postgres-url-file is required with --backend postgres")?;
            let url = config::read_secret(url_file).map_err(|e| e.to_string())?;
            let transport = match flags.postgres_transport {
                TransportKind::Tls => Transport::Tls {
                    ca_file: flags
                        .postgres_ca_file
                        .clone()
                        .ok_or("--postgres-ca-file is required with the tls transport")?,
                },
                TransportKind::LoopbackCleartext => Transport::LoopbackCleartext,
                TransportKind::TrustedProxy => Transport::TrustedProxy,
            };
            Ok(BackendSettings::Postgres(PostgresSettings {
                url,
                transport,
                schema: flags.postgres_schema.clone(),
                call_threads: flags.call_threads,
                replicas: flags.replicas,
            }))
        }
    }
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
    let db = tokio::task::spawn_blocking(move || config::open(&settings, Arc::new(SystemClock)))
        .await
        .map_err(|e| format!("the open of the database ended: {e}"))?
        .map_err(|e| format!("cannot open the database: {e:?}"))?;
    tracing::info!(backend = db.backend(), "the database is open at its layout");
    REGISTRY.register_collection(&METRICS);
    let state = AppState {
        store: Store::new(db, bounds),
        tokens: Arc::new(tokens),
        registry: &REGISTRY,
    };
    let listener = tokio::net::TcpListener::bind(flags.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", flags.listen))?;
    tracing::info!(listen = %flags.listen, "serving the store API");
    axum::serve(listener, http::router(state))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| format!("the server failed: {e}"))
}
