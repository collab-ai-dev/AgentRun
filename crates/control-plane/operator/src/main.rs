//! `agentrun-operator`: the Kubernetes operator. One replica (`Recreate`): it watches its
//! namespace's `Sandbox` and `SandboxBatch` resources and reconciles them through the public API.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::process::ExitCode;
use std::time::Duration;

use agentrun_cp_operator::api::HttpPublicApi;
use agentrun_cp_operator::config::{Flags, check};
use agentrun_cp_operator::{kubernetes, manifests};
use agentrun_telemetry::{LogStyle, LogWriter};
use clap::Parser;

fn main() -> ExitCode {
    let flags = Flags::parse();
    if flags.print_crds {
        return match manifests::crds_yaml() {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("agentrun-operator: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let style = match LogStyle::from_env() {
        Ok(style) => style,
        Err(e) => {
            eprintln!("agentrun-operator: the log settings are invalid: {e}");
            return ExitCode::FAILURE;
        }
    };
    let _log = match agentrun_telemetry::init(
        "agentrun-operator",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    ) {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("agentrun-operator: cannot start logging: {e}");
            return ExitCode::FAILURE;
        }
    };
    let (url, token) = match check(&flags) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if flags.check {
        return ExitCode::SUCCESS;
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
    match runtime.block_on(serve(flags, url, token)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(flags: Flags, url: String, token: String) -> Result<(), String> {
    let api = HttpPublicApi::new(&url, token, Duration::from_secs(flags.call_timeout_secs))
        .map_err(|e| format!("cannot load the trust roots: {e}"))?;
    let client = kube::Client::try_default()
        .await
        .map_err(|e| format!("cannot reach the Kubernetes API: {e}"))?;
    let namespace = flags
        .namespace
        .clone()
        .or_else(|| std::env::var("POD_NAMESPACE").ok())
        .unwrap_or_else(|| "default".to_owned());
    tracing::info!(namespace = %namespace, "the operator runs");
    kubernetes::run(client, &namespace, api).await;
    Ok(())
}
