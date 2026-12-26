//! `agentrun-operator`: the Kubernetes operator. One replica (`Recreate`): it watches its
//! namespace's `Sandbox` and `SandboxBatch` resources and reconciles them through the public API.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_operator::api::HttpPublicApi;
use agentrun_cp_operator::config::{Check, Flags, Settings};
use agentrun_cp_operator::kubernetes::{Health, KubeWriter};
use agentrun_cp_operator::metrics::METRICS;
use agentrun_cp_operator::reconcile::Operator;
use agentrun_cp_operator::secrets::Secrets;
use agentrun_cp_operator::{kubernetes, manifests};
use agentrun_metrics::Registry;
use agentrun_telemetry::{LogStyle, LogWriter, MetricsAddress, MetricsListener, health_router};
use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

/// Between two looks at the secret files.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The longest a stop waits for the passes on their way. A create that is cut off is found again by
/// its label.
const STOP: Duration = Duration::from_secs(20);

static REGISTRY: Registry = Registry::new();

fn say(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("agentrun-operator: {message}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if let (Some(from), Some(into)) = (&flags.install_secrets, &flags.into) {
        let installed = agentrun_secret_file::install_secrets(from, into);
        return say(installed
            .map(|names| format!("agentrun-operator: installed {}\n", names.join(", ")))
            .map_err(|e| e.to_string()));
    }
    if flags.print_crds {
        return say(manifests::crds_yaml().map_err(|e| e.to_string()));
    }
    let settings = match Settings::of(&flags) {
        Ok(settings) => settings,
        Err(message) => return say(Err(message)),
    };
    let secrets = || Secrets::read(settings.token_file.clone(), settings.api_ca_file.clone());
    match flags.check {
        None => {}
        Some(Check::Flags) => return ExitCode::SUCCESS,
        Some(Check::Full) => {
            let read = secrets().map_err(|e| e.to_string()).and_then(|_| {
                let access = flags.metrics_access();
                access.check_file().map_err(|e| format!("{e}: {e:?}"))
            });
            return say(read.map(|()| String::new()));
        }
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(e) => return say(Err(format!("the log settings are invalid: {e}"))),
    };
    let _log = match agentrun_telemetry::init(
        "agentrun-operator",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(e) => return say(Err(format!("cannot start logging: {e}"))),
    };
    let secrets = match secrets() {
        Ok(secrets) => secrets,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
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
    match runtime.block_on(serve(flags, settings, secrets)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(flags: Flags, settings: Settings, mut secrets: Secrets) -> Result<(), String> {
    // Taken before anything runs: until a process takes a signal, it ends the process.
    let watched = |kind| signal(kind).map_err(|e| format!("cannot watch the signals: {e}"));
    let mut hangup = watched(SignalKind::hangup())?;
    let mut terminate = watched(SignalKind::terminate())?;
    let mut interrupt = watched(SignalKind::interrupt())?;

    REGISTRY.register_collection(&METRICS);
    METRICS.secrets_current.set(1);
    let api = HttpPublicApi::new(
        &settings.api_url,
        secrets.token.clone(),
        secrets.dialer.clone(),
        settings.call_timeout,
    );
    let refusals = api.refusals();
    tokio::spawn(async move {
        loop {
            let is_told = tokio::select! {
                told = hangup.recv() => told.is_some(),
                () = refusals.notified() => {
                    // Every resource is refused at once: one reading serves them all.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    true
                }
                () = tokio::time::sleep(LOOK_EVERY) => false,
            };
            secrets.look(is_told, &METRICS);
        }
    });

    let health = Arc::new(Health::default());
    let listen = flags.metrics_listen;
    let access = flags.metrics_access();
    let listener = MetricsListener::bind(MetricsAddress::Tcp(listen), &access, &REGISTRY)
        .await
        .map_err(|e| format!("cannot serve metrics on {listen}: {e}"))?;
    let ready = {
        let health = Arc::clone(&health);
        move || health.ready()
    };
    let listener = listener.with_routes(health_router(|| Ok(()), ready));
    let (stop_tx, stop) = watch::channel(false);
    let stopped = |mut stop: watch::Receiver<bool>| async move {
        let _ = stop.wait_for(|told| *told).await;
    };
    tokio::spawn(listener.serve(stopped(stop.clone())));
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        let _ = stop_tx.send(true);
    });

    let client = kube::Client::try_default()
        .await
        .map_err(|e| format!("cannot reach the Kubernetes API: {e}"))?;
    let namespace = flags
        .namespace
        .clone()
        .or_else(|| std::env::var("POD_NAMESPACE").ok())
        .unwrap_or_else(|| "default".to_owned());
    let writer = KubeWriter::new(client.clone(), std::env::var("POD_NAME").ok());
    let clock = Arc::new(k8s_openapi::jiff::Timestamp::now);
    let operator = Operator::new(api, writer, settings.call_timeout, clock);
    tracing::info!(namespace = %namespace, "the operator runs");
    let work = kubernetes::run(client, &namespace, operator, health, stop.clone());
    let cut = async {
        stopped(stop).await;
        tokio::time::sleep(STOP).await;
    };
    tokio::select! {
        () = work => {}
        () = cut => tracing::warn!("the passes on their way are cut off"),
    }
    Ok(())
}
