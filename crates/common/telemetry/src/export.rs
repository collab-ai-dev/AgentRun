//! The export of a process's registry to files, as its configuration states it, and the end of
//! that export at a stop.

use std::path::PathBuf;

use agentrun_metrics::{ExportSettings, Exporter, PeriodicExport};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{Error, ExportSettingsSnafu};

/// The interval of a periodic export that states none, in seconds.
pub const DEFAULT_PERIODIC_INTERVAL_SECS: u64 = 60;

/// `[metrics]` of a configuration file: where the process writes its registry to files.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExportSection {
    /// Whether the registry is written once at exit, where a file for it is named.
    pub exit_snapshot: bool,
    /// The file of the exit snapshot; absolute. None writes no exit snapshot.
    pub exit_file: Option<PathBuf>,
    /// The periodic export; off where the section names none.
    pub periodic: Option<PeriodicSection>,
}

impl Default for ExportSection {
    fn default() -> Self {
        Self {
            exit_snapshot: true,
            exit_file: None,
            periodic: None,
        }
    }
}

/// `[metrics.periodic]`: the registry written every interval to one file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodicSection {
    /// The file; absolute, and not the exit file.
    pub file: PathBuf,
    /// The interval, in seconds; at least 10.
    #[serde(default = "default_interval_secs")]
    pub interval_secs: u64,
}

fn default_interval_secs() -> u64 {
    DEFAULT_PERIODIC_INTERVAL_SECS
}

impl ExportSection {
    /// The export the section asks, checked; none where it names no file to write.
    pub fn settings(&self) -> Result<Option<ExportSettings>, Error> {
        let exit_file = self.exit_file.clone().filter(|_| self.exit_snapshot);
        if exit_file.is_none() && self.periodic.is_none() {
            return Ok(None);
        }
        let settings = ExportSettings {
            exit_snapshot: exit_file.is_some(),
            exit_file: exit_file.unwrap_or_default(),
            periodic: self.periodic.as_ref().map(|periodic| PeriodicExport {
                interval_secs: periodic.interval_secs,
                file: periodic.file.clone(),
            }),
        };
        settings.validate().context(ExportSettingsSnafu)?;
        Ok(Some(settings))
    }
}

/// Ends `exporter` as its process stops: the periodic export ends and the exit snapshot is
/// written. A failure is logged and never fails the stop.
pub fn finish_export(exporter: Option<Exporter>) {
    let Some(exporter) = exporter else {
        return;
    };
    if let Err(error) = exporter.finish() {
        tracing::warn!(%error, "the metrics were not written at exit: {error:?}");
    }
}

#[cfg(test)]
#[path = "export.test.rs"]
mod tests;
