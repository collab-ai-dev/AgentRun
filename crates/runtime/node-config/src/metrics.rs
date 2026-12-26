//! The `metrics` section: the files the control process writes its metrics to; and the rule of the
//! other processes' metrics listeners.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::values::Check;

/// The shortest interval of the periodic export, in seconds.
pub const METRICS_INTERVAL_MIN_SECS: u64 = 10;

/// The `[metrics]` section: the control process's metrics written once at its stop, and every
/// interval where a file for it is named.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsSettings {
    /// Whether the metrics are written once at the stop.
    pub exit_snapshot: bool,
    /// The exit snapshot's file; `metrics/exit.prom` under the run directory where unset.
    pub exit_file: Option<PathBuf>,
    /// The periodic export; off where unset.
    pub periodic: Option<PeriodicMetricsSettings>,
}

/// The `[metrics.periodic]` section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodicMetricsSettings {
    /// The file; absolute, and not the exit file.
    pub file: PathBuf,
    /// The interval, in seconds.
    #[serde(default = "default_interval_secs")]
    pub interval_secs: u64,
}

fn default_interval_secs() -> u64 {
    60
}

impl Default for MetricsSettings {
    fn default() -> Self {
        MetricsSettings {
            exit_snapshot: true,
            exit_file: None,
            periodic: None,
        }
    }
}

impl MetricsSettings {
    /// The exit snapshot's file on a node whose run directory is `run_dir`.
    pub fn exit_file(&self, run_dir: &Path) -> PathBuf {
        self.exit_file
            .clone()
            .unwrap_or_else(|| run_dir.join("metrics").join("exit.prom"))
    }

    pub(crate) fn check(&self, run_dir: &Path, check: &mut Check) {
        if let Some(file) = &self.exit_file {
            check.absolute("metrics.exit_file", file);
        }
        if let Some(periodic) = &self.periodic {
            check.absolute("metrics.periodic.file", &periodic.file);
            check.at_least(
                "metrics.periodic.interval_secs",
                periodic.interval_secs,
                METRICS_INTERVAL_MIN_SECS,
            );
            check.rule(
                !self.exit_snapshot || periodic.file != self.exit_file(run_dir),
                "metrics.periodic.file",
                "not the exit snapshot's file",
            );
        }
    }
}

/// Refuses a metrics listener of `section` that other hosts reach by omission: it asks for a token,
/// or the file says that it is open.
pub(crate) fn check_listener(
    check: &mut Check,
    section: &str,
    listen: SocketAddr,
    token_file: Option<&Path>,
    is_open: bool,
) {
    let key = format!("{section}.metrics_token_file");
    if let Some(file) = token_file {
        check.absolute(&key, file);
    }
    check.rule(
        !(is_open && token_file.is_some()),
        &key,
        "not beside metrics_open = true",
    );
    check.rule(
        is_open || token_file.is_some() || listen.ip().is_loopback(),
        &key,
        "needed on a metrics listener that is not loopback, unless metrics_open = true",
    );
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
