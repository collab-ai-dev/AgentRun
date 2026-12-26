//! The operator's flags, and what they come to.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_telemetry::MetricsAccess;
use agentrun_tls::DialMode;
use clap::Parser;

/// The operator's flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-operator", version)]
pub struct Flags {
    /// The public API.
    #[arg(long)]
    pub api_url: Option<String>,
    /// How the operator reaches it: `tls`, `loopback-cleartext`, or `trusted-proxy` where
    /// something on the path encrypts an `http` URL. By default what the URL's scheme says, and
    /// then cleartext reaches a loopback address only.
    #[arg(long)]
    pub api_transport: Option<DialMode>,
    /// The certificate authority of the API's certificate, in PEM: the only one trusted. By
    /// default the host's roots are.
    #[arg(long)]
    pub api_ca_file: Option<PathBuf>,
    /// A file that holds the tenant's bearer token.
    #[arg(long)]
    pub token_file: Option<PathBuf>,
    /// The namespace whose resources the operator reconciles; else `POD_NAMESPACE`, else
    /// `default`.
    #[arg(long)]
    pub namespace: Option<String>,
    /// The longest a create waits for its guest; every other call waits 30 s at most.
    #[arg(long, default_value_t = 120)]
    pub call_timeout_secs: u64,
    /// Where the metrics and the health are served.
    #[arg(long, default_value = "127.0.0.1:2675")]
    pub metrics_listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens, one a line. A metrics listener that other
    /// hosts reach needs it, or --metrics-open.
    #[arg(long)]
    pub metrics_token_file: Option<PathBuf>,
    /// The metrics are for whoever reaches the listener.
    #[arg(long, conflicts_with = "metrics_token_file")]
    pub metrics_open: bool,
    /// Prints the resource definitions as YAML and exits.
    #[arg(long)]
    pub print_crds: bool,
    /// Checks the flags and exits; `--check=full` reads the files that they name too.
    #[arg(long, value_enum, num_args = 0..=1, require_equals = true, default_missing_value = "flags")]
    pub check: Option<Check>,
    /// Copies the files of a mounted Secret into the directory of `--into`, as this process may
    /// read them, prints their names and exits. Needs no other option: a pod's first container
    /// runs it.
    #[arg(long, value_name = "DIR", requires = "into")]
    pub install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    pub into: Option<PathBuf>,
}

impl Flags {
    /// Who may read the metrics.
    pub fn metrics_access(&self) -> MetricsAccess {
        MetricsAccess {
            token_file: self.metrics_token_file.clone(),
            is_open: self.metrics_open,
        }
    }
}

/// What a check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Check {
    /// The flags alone.
    Flags,
    /// Every file a start reads.
    Full,
}

/// What a start needs, out of the flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The public API.
    pub api_url: String,
    /// The certificate authority trusted alone.
    pub api_ca_file: Option<PathBuf>,
    /// The file of the tenant's bearer token.
    pub token_file: PathBuf,
    /// The longest a create waits.
    pub call_timeout: Duration,
}

impl Settings {
    /// What `flags` come to. Reads no file.
    pub fn of(flags: &Flags) -> Result<Self, String> {
        let api_url = flags.api_url.clone().ok_or("--api-url is required")?;
        // The operator shows a token and no certificate, so an https URL needs nothing more.
        let mode = DialMode::of(&api_url, flags.api_transport, true)
            .map_err(|e| format!("--api-url: {e}"))?;
        if flags.api_ca_file.is_some() && mode != DialMode::Tls {
            return Err("--api-ca-file needs an https --api-url".to_owned());
        }
        if !(1..=3_600).contains(&flags.call_timeout_secs) {
            return Err("--call-timeout-secs is 1 to 3600".to_owned());
        }
        flags
            .metrics_access()
            .check(flags.metrics_listen)
            .map_err(|e| e.to_string())?;
        Ok(Settings {
            api_url,
            api_ca_file: flags.api_ca_file.clone(),
            token_file: flags.token_file.clone().ok_or("--token-file is required")?,
            call_timeout: Duration::from_secs(flags.call_timeout_secs),
        })
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
