//! `agentrun-desktop-gateway`: the browser RDP bridge to desktop guests. It reads its settings
//! from `--config FILE` and its flags, checks them (`--check` stops there), and serves until it
//! is told to stop.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_dp_desktop_gateway::{FileSettings, Settings, metrics, prepare, serve};
use agentrun_metrics::Registry;
use agentrun_telemetry::{LogStyle, LogWriter};
use clap::Parser;

/// The desktop gateway.
#[derive(Debug, Parser)]
#[command(name = "agentrun-desktop-gateway", version)]
struct Flags {
    /// The configuration file; flags override its keys.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Checks the configuration and the assets, then exits.
    #[arg(long)]
    check: bool,
    /// The loopback address to listen on.
    #[arg(long)]
    listen: Option<SocketAddr>,
    /// The one browser origin served (`https://host[:port]`).
    #[arg(long)]
    browser_origin: Option<String>,
    /// An owner endpoint a browser may name; repeat for each.
    #[arg(long = "owner-endpoint")]
    owner_endpoints: Vec<String>,
    /// The directory of the page's assets.
    #[arg(long)]
    assets_dir: Option<PathBuf>,
    /// The PEM bundle of the certificate authorities of https owner endpoints.
    #[arg(long)]
    owner_ca_file: Option<PathBuf>,
    /// Where metrics are served.
    #[arg(long)]
    metrics_listen: Option<SocketAddr>,
    /// The connections admitted at once (1 to 4,096).
    #[arg(long)]
    max_connections: Option<usize>,
}

static REGISTRY: Registry = Registry::new();

fn settings(flags: Flags) -> Result<(Settings, bool), String> {
    let file = match &flags.config {
        Some(path) => FileSettings::read(path).map_err(|error| format!("{error:?}"))?,
        None => FileSettings::default(),
    };
    let over = FileSettings {
        listen: flags.listen,
        browser_origin: flags.browser_origin,
        owner_endpoints: (!flags.owner_endpoints.is_empty()).then_some(flags.owner_endpoints),
        assets_dir: flags.assets_dir,
        owner_ca_file: flags.owner_ca_file,
        metrics_listen: flags.metrics_listen,
        max_connections: flags.max_connections,
    };
    let settings = file
        .overlay(over)
        .settle()
        .map_err(|error| format!("{error:?}"))?;
    Ok((settings, flags.check))
}

async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = interrupt => {}
                    _ = terminate.recv() => {}
                }
            }
            Err(_) => {
                let _ = interrupt.await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = interrupt.await;
    }
}

fn main() -> ExitCode {
    let (settings, check) = match settings(Flags::parse()) {
        Ok(found) => found,
        Err(error) => {
            eprintln!("agentrun-desktop-gateway: invalid configuration: {error}");
            return ExitCode::from(2);
        }
    };
    if check {
        return match prepare(&settings) {
            Ok((assets, _)) => {
                println!(
                    "agentrun-desktop-gateway: configuration ok ({} assets, {} owner endpoints)",
                    assets.len(),
                    settings.owner_endpoints.len()
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("agentrun-desktop-gateway: {error:?}");
                ExitCode::from(2)
            }
        };
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(error) => {
            eprintln!("agentrun-desktop-gateway: {error:?}");
            return ExitCode::from(2);
        }
    };
    let _log = match agentrun_telemetry::init(
        "agentrun-desktop-gateway",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("agentrun-desktop-gateway: {error:?}");
            return ExitCode::from(2);
        }
    };
    metrics::register(&REGISTRY);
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
    match runtime.block_on(serve(settings, &REGISTRY, shutdown())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error = ?error, "the desktop gateway failed");
            ExitCode::FAILURE
        }
    }
}
