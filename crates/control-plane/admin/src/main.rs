//! `agentrun-admin`: the admin worker. Flags and environment only; `--check` validates them and
//! exits.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::process::ExitCode;
use std::sync::Arc;

use agentrun_cp_admin::config::{Flags, Tokens};
use agentrun_cp_admin::metrics::METRICS;
use agentrun_cp_admin::production::{self, export_settings};
use agentrun_cp_admin::worker::Worker;
use agentrun_identity::ProcessEpoch;
use agentrun_metrics::{Exporter, Registry};
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener};
use clap::Parser;

static REGISTRY: Registry = Registry::new();

async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = interrupt.await;
            return;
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
    let tokens = match Tokens::from_lookup(|name| std::env::var(name).ok()) {
        Ok(tokens) => tokens,
        Err(e) => {
            tracing::error!(error = %e, "the environment is incomplete");
            return ExitCode::FAILURE;
        }
    };
    if flags.check {
        return match production::check(&flags, &tokens) {
            Ok(_) => ExitCode::SUCCESS,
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
    match runtime.block_on(serve(flags, tokens)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(flags: Flags, tokens: Tokens) -> Result<(), String> {
    let epoch = ProcessEpoch::new_v7();
    let ctx = production::build(&flags, tokens, epoch).map_err(|e| format!("{e:?}"))?;
    REGISTRY.register_collection(&METRICS);
    REGISTRY.register_collection(&agentrun_cp_derived::metrics::DERIVED_METRICS);
    agentrun_tls::register_metrics(&REGISTRY);
    tokio::spawn(agentrun_tls::keep_identities(std::future::pending()));
    let exporter = match export_settings(&flags) {
        Some(settings) => Some(Exporter::start(&REGISTRY, settings).map_err(|e| e.to_string())?),
        None => None,
    };
    let listener = MetricsListener::bind(MetricsAddress::Tcp(flags.metrics_listen), &REGISTRY)
        .await
        .map_err(|e| e.to_string())?;
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let metrics = tokio::spawn(listener.serve(async move {
        let mut stop_rx = stop_rx;
        let _ = stop_rx.changed().await;
    }));
    tracing::info!(worker = %ctx.settings.worker_id, cell = %ctx.settings.cell_id, "the admin worker runs");
    let worker = Arc::new(Worker::new(ctx, epoch));
    worker.run(shutdown()).await;
    let _ = stop_tx.send(true);
    let _ = metrics.await;
    agentrun_telemetry::finish_export(exporter);
    Ok(())
}
