//! `agentrun-store`: the control store's replica. It opens the database, holds its layout, and
//! serves the store API until it is told to stop. `--check` checks the flags and the files they
//! name (the connection string and the role tokens) and exits without opening the database.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_store::backend::SystemClock;
use agentrun_cp_store::config::{self, BackendSettings, DatabaseFlags, MetricsFlags};
use agentrun_cp_store::http::{self, AppState, RoleTokens, Tokens};
use agentrun_cp_store::logic::{Limits, Pushed};
use agentrun_cp_store::metrics::METRICS;
use agentrun_cp_store::serve::ListenFlags;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_metrics::{Exporter, Registry};
use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind, signal};

/// The control store.
#[derive(Debug, Parser)]
#[command(name = "agentrun-store", version)]
struct Flags {
    /// The listeners and the transport.
    #[command(flatten)]
    listen: ListenFlags,
    /// The database.
    #[command(flatten)]
    database: DatabaseFlags,
    /// The replicas that serve the PostgreSQL database, a third one that a rollout starts included:
    /// together they may not run out of its connections.
    #[arg(long)]
    replicas: Option<usize>,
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
    /// The toolkits of one tenant that every node holds.
    #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..=1024))]
    max_pushed_toolkits_per_tenant: u32,
    /// The toolkits of the cell that every node holds.
    #[arg(long, default_value_t = 64, value_parser = clap::value_parser!(u32).range(1..=1024))]
    max_pushed_toolkits: u32,
    /// The size of the toolkits that every node holds, in MiB.
    #[arg(long, default_value_t = 16_384, value_parser = clap::value_parser!(u64).range(1..=1 << 30))]
    max_pushed_toolkits_mib: u64,
    /// The API server role's token file: one token to a line, the oldest first.
    #[arg(long, required_unless_present = "install_secrets")]
    api_server_token_file: Option<PathBuf>,
    /// The admin worker role's token file.
    #[arg(long, required_unless_present = "install_secrets")]
    admin_worker_token_file: Option<PathBuf>,
    /// The collector role's token file; a store without one admits no collector.
    #[arg(long)]
    collector_token_file: Option<PathBuf>,
    /// The scraper role's token file; a store without one admits no scraper.
    #[arg(long)]
    scraper_token_file: Option<PathBuf>,
    /// The files the metrics are written to.
    #[command(flatten)]
    metrics: MetricsFlags,
    /// Logs as JSON lines.
    #[arg(long)]
    log_json: bool,
    /// Checks the flags and the files they name, then exits without opening the database.
    #[arg(long)]
    check: bool,
    /// Copy the secrets of a mounted Secret into `--into` as files this process takes, and exit;
    /// reads nothing else. For the init container of a pod.
    #[arg(long, value_name = "DIR", requires = "into")]
    install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    into: Option<PathBuf>,
}

static REGISTRY: Registry = Registry::new();

fn settings(flags: &Flags) -> Result<BackendSettings, String> {
    let settings = flags
        .database
        .settings(flags.call_threads, flags.replicas.unwrap_or(1))
        .map_err(|e| e.to_string())?;
    match (&settings, flags.replicas) {
        (BackendSettings::Postgres(_), None) => {
            Err("--replicas is required with --backend postgres".to_owned())
        }
        (BackendSettings::Sqlite { .. }, Some(replicas)) if replicas != 1 => {
            Err("a SQLite file has one replica".to_owned())
        }
        _ => Ok(settings),
    }
}

fn tokens(flags: &Flags) -> Result<RoleTokens, String> {
    let read = |file: &Option<PathBuf>| match file {
        Some(file) => {
            let text = config::read_secret_text(file).map_err(|e| e.to_string())?;
            match http::tokens_of(&text) {
                tokens if tokens.is_empty() => Err(format!("{} has no token", file.display())),
                tokens => Ok(tokens),
            }
        }
        None => Ok(Vec::new()),
    };
    Ok(RoleTokens {
        api_server: read(&flags.api_server_token_file)?,
        admin_worker: read(&flags.admin_worker_token_file)?,
        collector: read(&flags.collector_token_file)?,
        scraper: read(&flags.scraper_token_file)?,
    })
}

fn watched(kind: SignalKind) -> Result<Signal, String> {
    signal(kind).map_err(|e| format!("cannot watch the signals: {e}"))
}

/// Resolves when the store is told to stop.
async fn told(terminate: &mut Signal, interrupt: &mut Signal) {
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

/// Reads the role token files again on each `SIGHUP`. Tokens that do not check leave the old ones.
fn reload_on_hangup(mut hangup: Signal, flags: Flags, tokens: Arc<Tokens>) {
    tokio::spawn(async move {
        while hangup.recv().await.is_some() {
            let read = self::tokens(&flags);
            match read.and_then(|read| tokens.replace(&read).map_err(|e| e.to_string())) {
                Ok(()) => tracing::info!("the role tokens were read again"),
                Err(error) => tracing::warn!(%error, "the role tokens stay as they were"),
            }
        }
    });
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        return match agentrun_secret_file::install_secrets(from, into) {
            Ok(names) => {
                println!("agentrun-store: installed {}", names.join(", "));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-store: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if flags.check {
        let checked = settings(&flags)
            .and_then(|_| tokens(&flags))
            .and_then(|tokens| Tokens::of(&tokens).map_err(|e| e.to_string()))
            .and_then(|_| flags.listen.check().map_err(|e| e.to_string()))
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
    // Until a process takes a signal, it ends the process: a tool that writes a token and sends
    // `SIGHUP` right after a start would kill the store. What stops it may end the open below.
    let hangup = watched(SignalKind::hangup())?;
    let settings = settings(&flags)?;
    let tokens = Tokens::of(&tokens(&flags)?).map_err(|e| e.to_string())?;
    let identity = flags.listen.check().map_err(|e| e.to_string())?;
    let bounds = CallBounds {
        call_threads: flags.call_threads,
        call_queue: flags.call_queue,
    };
    let limits = Limits {
        max_open_operations: flags.max_open_operations,
        pushed: Pushed {
            per_tenant: flags.max_pushed_toolkits_per_tenant,
            total: flags.max_pushed_toolkits,
            total_bytes: flags.max_pushed_toolkits_mib << 20,
        },
    };
    let db = tokio::task::spawn_blocking(move || config::open(&settings, Arc::new(SystemClock)))
        .await
        .map_err(|e| format!("the open of the database ended: {e}"))?
        .map_err(|e| format!("cannot open the database: {e:?}"))?;
    tracing::info!(backend = db.backend(), "the database is open at its layout");
    let mut terminate = watched(SignalKind::terminate())?;
    let mut interrupt = watched(SignalKind::interrupt())?;
    REGISTRY.register_collection(&METRICS);
    agentrun_tls::register_metrics(&REGISTRY);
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
    tokio::spawn(state.store.clone().watch_database());
    tokio::spawn(state.store.clone().watch_backlog());
    let listener = flags
        .listen
        .bind(identity)
        .await
        .map_err(|e| e.to_string())?;
    let health = flags.listen.serve_health(&state.store).await;
    health.map_err(|e| e.to_string())?;
    tokio::spawn(agentrun_tls::keep_identities(std::future::pending()));
    let listen = flags.listen.clone();
    reload_on_hangup(hangup, flags, Arc::clone(&state.tokens));
    let store = state.store.clone();
    let stop = async {
        told(&mut terminate, &mut interrupt).await;
        tracing::info!("stopping: not ready any more");
        store.leaves();
        tokio::select! {
            () = tokio::time::sleep(listen.lame_duck()) => {}
            () = told(&mut terminate, &mut interrupt) => {}
        }
        tracing::info!("stopping: no connection is accepted");
    };
    let router = http::router(state);
    listen.serve(listener, router, stop).await;
    agentrun_telemetry::finish_export(exporter);
    Ok(())
}
