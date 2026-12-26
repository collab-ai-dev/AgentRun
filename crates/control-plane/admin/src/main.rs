//! `agentrun-admin`: the admin worker. It takes flags alone, and its secrets from the files that
//! they name; `--check` validates the flags and exits, `--check=full` reads the files too.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_admin::config::{Check, Flags};
use agentrun_cp_admin::metrics::METRICS;
use agentrun_cp_admin::production::{self, export_settings};
use agentrun_cp_admin::reload::{LOOK_EVERY, Reloader};
use agentrun_cp_admin::worker::Worker;
use agentrun_identity::ProcessEpoch;
use agentrun_metrics::{Exporter, Registry};
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener, health_router};
use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind, signal};

static REGISTRY: Registry = Registry::new();

/// The signals the worker acts on. They are taken before anything runs: until a process takes one,
/// it ends the process, and a tool that writes a token and sends `SIGHUP` right after a start would
/// kill the worker.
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

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        return match agentrun_secret_file::install_secrets(from, into) {
            Ok(names) => {
                println!("agentrun-admin: installed {}", names.join(", "));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-admin: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(e) => {
            eprintln!("agentrun-admin: the log settings are invalid: {e}");
            return ExitCode::FAILURE;
        }
    };
    let _log = match agentrun_telemetry::init(
        "agentrun-admin",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("agentrun-admin: cannot start logging: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(check) = flags.check {
        let checked = production::check(&flags).and_then(|_| match check {
            Check::Flags => Ok(()),
            Check::Full => production::check_files(&flags),
        });
        return match checked {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                tracing::error!(error = %e, "the settings are invalid");
                ExitCode::FAILURE
            }
        };
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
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
    let epoch = ProcessEpoch::new_v7();
    let Signals {
        mut hangup,
        mut terminate,
        mut interrupt,
    } = Signals::take().map_err(|e| format!("cannot watch the signals: {e}"))?;
    let mut reloader = Reloader::read(flags.clone()).map_err(|e| format!("{e:?}"))?;
    let tokens = reloader.tokens();
    let ctx = production::build(&flags, tokens, epoch).map_err(|e| format!("{e:?}"))?;
    tokio::spawn(async move {
        loop {
            let is_told = tokio::select! {
                told = hangup.recv() => told.is_some(),
                () = tokio::time::sleep(LOOK_EVERY) => false,
            };
            reloader.look(is_told, &METRICS);
        }
    });
    REGISTRY.register_collection(&METRICS);
    REGISTRY.register_collection(&agentrun_cp_derived::metrics::DERIVED_METRICS);
    agentrun_tls::register_metrics(&REGISTRY);
    tokio::spawn(agentrun_tls::keep_identities(std::future::pending()));
    let exporter = match export_settings(&flags) {
        Some(settings) => Some(Exporter::start(&REGISTRY, settings).map_err(|e| e.to_string())?),
        None => None,
    };
    let address = MetricsAddress::Tcp(flags.metrics_listen);
    let listener = MetricsListener::bind(address, &flags.metrics_access(), &REGISTRY)
        .await
        .map_err(|e| e.to_string())?;
    // A worker that cannot reach the store, or whose token it refuses, does not take the place of
    // one that can.
    let ready = {
        let ctx = Arc::clone(&ctx);
        move || match ctx.tenure.hears_the_store() {
            true => Ok(()),
            false => Err("the store answered no claim within a lease"),
        }
    };
    let worker = Arc::new(Worker::new(Arc::clone(&ctx), epoch));
    let live = {
        let worker = Arc::clone(&worker);
        move || worker.is_live()
    };
    let listener = listener.with_routes(health_router(live, ready));
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let metrics = tokio::spawn(listener.serve(async move {
        let mut stop_rx = stop_rx;
        let _ = stop_rx.changed().await;
    }));
    tracing::info!(worker = %ctx.settings.worker_id, cell = %ctx.settings.cell_id, "the admin worker runs");
    let stopped = async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    };
    worker.run(stopped).await;
    let _ = stop_tx.send(true);
    let _ = metrics.await;
    agentrun_telemetry::finish_export(exporter);
    Ok(())
}
