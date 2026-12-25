//! `agentrun-desktop-gateway`: the browser RDP bridge to desktop guests. It reads its settings
//! from `--config FILE` and its flags, checks them (`--check` stops there), and serves until it
//! is told to stop. A change of its owner endpoints or of the owners' CA it takes while it runs, within
//! seconds or at once at `SIGHUP`.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_dp_desktop_gateway::{FileSettings, Reloader, Result, Settings, metrics, serve};
use agentrun_metrics::Registry;
use agentrun_telemetry::{LogStyle, LogWriter};
use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};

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
    /// The file in which the public ingress of this host keeps the table of the cell's nodes, in
    /// place of the owner endpoints.
    #[arg(long)]
    owner_table_file: Option<PathBuf>,
    /// The directory of the page's assets.
    #[arg(long)]
    assets_dir: Option<PathBuf>,
    /// The PEM bundle of the certificate authorities of https owner endpoints.
    #[arg(long)]
    owner_ca_file: Option<PathBuf>,
    /// Where metrics are served.
    #[arg(long)]
    metrics_listen: Option<SocketAddr>,
    /// The secret file of the scraper's bearer tokens, one a line. A metrics listener that other
    /// hosts reach needs it, or --metrics-open.
    #[arg(long)]
    metrics_token_file: Option<PathBuf>,
    /// The metrics are for whoever reaches the listener.
    #[arg(long, conflicts_with = "metrics_token_file")]
    metrics_open: bool,
    /// The connections admitted at once (1 to 4,096).
    #[arg(long)]
    max_connections: Option<usize>,
}

static REGISTRY: Registry = Registry::new();

impl Flags {
    fn over(&self) -> FileSettings {
        let owner_endpoints = self.owner_endpoints.clone();
        FileSettings {
            listen: self.listen,
            browser_origin: self.browser_origin.clone(),
            owner_endpoints: (!owner_endpoints.is_empty()).then_some(owner_endpoints),
            owner_table_file: self.owner_table_file.clone(),
            assets_dir: self.assets_dir.clone(),
            owner_ca_file: self.owner_ca_file.clone(),
            metrics_listen: self.metrics_listen,
            metrics_token_file: self.metrics_token_file.clone(),
            metrics_open: self.metrics_open.then_some(true),
            max_connections: self.max_connections,
            ..FileSettings::default()
        }
    }

    /// The settings of the file as it is now, under the flags.
    fn settings(&self) -> Result<Settings> {
        let file = match &self.config {
            Some(path) => FileSettings::read(path)?,
            None => FileSettings::default(),
        };
        file.overlay(self.over()).settle()
    }
}

async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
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

fn main() -> ExitCode {
    let flags = Flags::parse();
    let check = flags.check;
    let reloader = match Reloader::start(flags.config.clone(), move || flags.settings()) {
        Ok(reloader) => reloader,
        Err(error) => {
            eprintln!("agentrun-desktop-gateway: invalid configuration: {error:?}");
            return ExitCode::from(2);
        }
    };
    if check {
        let gateway = reloader.gateway();
        println!(
            "agentrun-desktop-gateway: configuration ok ({} assets, {} owner endpoints)",
            gateway.assets(),
            gateway.owners().now().len()
        );
        return ExitCode::SUCCESS;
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
    let run = async {
        let hangup = signal(SignalKind::hangup()).map_err(|error| error.to_string())?;
        let served = serve(reloader, &REGISTRY, hangup, shutdown()).await;
        served.map_err(|error| format!("{error:?}"))
    };
    match runtime.block_on(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error, "the desktop gateway failed");
            ExitCode::FAILURE
        }
    }
}
