//! `agentrun-collector`: the only process that deletes from a durable origin. It reads its file,
//! claims its origin's tenure each round and runs the condemnation protocol until it is told to
//! stop; `--once` runs one round, `--check` checks the file and reads no secret, `--check=full`
//! reads every file a start reads.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_collector::{
    Collector, CollectorConfig, HttpCaller, HttpNodes, HttpStore, METRICS, Secrets, SystemClock,
};
use agentrun_identity::ProcessEpoch;
use agentrun_metrics::Registry;
use agentrun_origin::{ClientSettings, Origin, OriginClient};
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener, health_router};
use agentrun_tls::HopIdentity;
use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;

/// Between two looks at the secret files.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long after a claim that the store did not answer the next one is made.
const CLAIM_AGAIN: Duration = Duration::from_secs(5);

static REGISTRY: Registry = Registry::new();

/// The collector.
#[derive(Debug, Parser)]
#[command(name = "agentrun-collector", version)]
struct Flags {
    /// The configuration file.
    #[arg(long, default_value = "/etc/agentrun-collector/collector.toml")]
    config: PathBuf,
    /// Check the configuration and exit; `--check=full` reads the secret files and the certificate
    /// that it names too.
    #[arg(long, value_enum, num_args = 0..=1, require_equals = true, default_missing_value = "file")]
    check: Option<Check>,
    /// Copies the files of a mounted Secret into the directory of `--into`, as this process may read
    /// them, prints their names and exits. Needs no other option: a pod's first container runs it.
    #[arg(long, value_name = "DIR", requires = "into")]
    install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    into: Option<PathBuf>,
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

/// What a check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Check {
    /// The configuration file alone.
    File,
    /// Every file a start reads.
    Full,
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        return match agentrun_secret_file::install_secrets(from, into) {
            Ok(names) => {
                println!("agentrun-collector: installed {}", names.join(", "));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-collector: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let config = match CollectorConfig::load(&flags.config) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("agentrun-collector: {error}\n{error:?}");
            return ExitCode::FAILURE;
        }
    };
    let listen = flags.metrics_listen.unwrap_or(config.metrics.listen);
    if let Err(error) = config.metrics.access().check(listen) {
        eprintln!("agentrun-collector: {error}");
        return ExitCode::FAILURE;
    }
    if let Some(check) = flags.check {
        if check == Check::Full
            && let Err(message) = check_files(&config)
        {
            eprintln!("agentrun-collector: {message}");
            return ExitCode::FAILURE;
        }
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

/// Reads every file that a start reads.
fn check_files(config: &CollectorConfig) -> Result<(), String> {
    Secrets::read(config).map_err(|e| e.to_string())?;
    config.origin.check_secrets().map_err(|e| e.to_string())?;
    let access = config.metrics.access();
    access.check_file().map_err(|e| format!("{e}: {e:?}"))?;
    identity(config).map(drop)
}

fn identity(config: &CollectorConfig) -> Result<Option<HopIdentity>, String> {
    let Some(tls) = &config.tls else {
        return Ok(None);
    };
    HopIdentity::load(&tls.files())
        .map(Some)
        .map_err(|e| format!("the transport identity does not load: {e}"))
}

/// The signals the collector acts on. They are taken before anything runs: until a process takes
/// one, it ends the process.
struct Signals {
    hangup: Signal,
    terminate: Signal,
    interrupt: Signal,
}

impl Signals {
    fn take() -> std::io::Result<Self> {
        Ok(Signals {
            hangup: signal(SignalKind::hangup())?,
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }
}

async fn run(flags: Flags, config: CollectorConfig) -> Result<ExitCode, String> {
    let worker_id = flags
        .worker_id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .ok_or("--worker-id is required to run")?;
    let Signals {
        mut hangup,
        mut terminate,
        mut interrupt,
    } = Signals::take().map_err(|e| format!("cannot watch the signals: {e}"))?;
    let mut secrets = Secrets::read(&config).map_err(|e| e.to_string())?;
    let identity = identity(&config)?;
    let settings = config.collector;
    let timeout = settings.call_timeout();
    let store = Arc::new(HttpStore::new(
        Arc::new(HttpCaller::new(identity.clone(), timeout)),
        &config.store_url,
        secrets.store.clone(),
    ));
    let stated = Arc::new(config.stated_nodes().map_err(|e| e.to_string())?);
    let nodes = Arc::new(HttpNodes::new(
        Arc::new(HttpCaller::to_nodes(identity, stated, timeout)),
        secrets.nodes.clone(),
    ));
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
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        let _ = stop_tx.send(true);
    });
    tokio::spawn(async move {
        loop {
            let is_told = tokio::select! {
                told = hangup.recv() => told.is_some(),
                () = tokio::time::sleep(LOOK_EVERY) => false,
            };
            match secrets.look(is_told) {
                Ok(true) => tracing::info!("the secret files were read again"),
                Ok(false) => {}
                Err(error) => {
                    tracing::error!(%error, "the secret files are refused, and the secrets in use stay");
                }
            }
        }
    });
    let listen = flags.metrics_listen.unwrap_or(config.metrics.listen);
    let access = config.metrics.access();
    let listener = MetricsListener::bind(MetricsAddress::Tcp(listen), &access, &REGISTRY)
        .await
        .map_err(|e| format!("cannot serve metrics on {listen}: {e}"))?;
    let ready = {
        let store = Arc::clone(&store);
        move || match store.is_answered() {
            true => Ok(()),
            false => Err("the store did not answer the last claim of the tenure"),
        }
    };
    let listener = listener.with_routes(health_router(|| Ok(()), ready));
    let mut metrics_stop = stop_rx.clone();
    tokio::spawn(async move {
        let stopped = async move {
            let _ = metrics_stop.wait_for(|stop| *stop).await;
        };
        listener.serve(stopped).await;
    });

    let holder = format!("{worker_id}/{}", ProcessEpoch::new_v7());
    let collector = Collector::new(
        holder,
        settings,
        origin,
        Arc::clone(&store),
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
        // A round that got no tenure for want of an answer did nothing: the next one waits for the
        // store, not for the round period.
        let pause = match failed && !store.is_answered() {
            true => settings.interval().min(CLAIM_AGAIN),
            false => settings.interval(),
        };
        tokio::select! {
            _ = tokio::time::sleep(pause) => {}
            _ = stop_rx.wait_for(|stop| *stop) => {
                tracing::info!("stopped");
                return Ok(ExitCode::SUCCESS);
            }
        }
    }
}
