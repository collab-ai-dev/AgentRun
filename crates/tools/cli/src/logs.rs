//! The command line's logs: none by default, so its output is only its results; with
//! `--verbose`, or where `RUST_LOG` or `AGENTRUN_LOG` names a filter, the process's standard
//! log on standard error.

use agentrun_telemetry::{LogGuard, LogStyle, LogWriter};
use snafu::ResultExt;

use crate::error::{CliError, LogsSnafu};

/// The filter of `--verbose` where the environment names none.
pub const VERBOSE_FILTER: &str = "agentrun=debug,warn";

/// The log style: `None` where nothing asks for logs.
pub fn style(verbose: bool, environment_filter: bool) -> Result<Option<LogStyle>, CliError> {
    if !verbose && !environment_filter {
        return Ok(None);
    }
    let mut style = LogStyle::from_env().context(LogsSnafu)?;
    if !environment_filter {
        style.filter = VERBOSE_FILTER.to_string();
    }
    Ok(Some(style))
}

/// Installs the logs the options and the environment ask for.
pub fn init(verbose: bool) -> Result<Option<LogGuard>, CliError> {
    let environment_filter =
        std::env::var_os("RUST_LOG").is_some() || std::env::var_os("AGENTRUN_LOG").is_some();
    let Some(style) = style(verbose, environment_filter)? else {
        return Ok(None);
    };
    agentrun_telemetry::init(
        "agentrun",
        env!("CARGO_PKG_VERSION"),
        &style,
        LogWriter::Stderr,
    )
    .map(Some)
    .context(LogsSnafu)
}

#[cfg(test)]
#[path = "logs.test.rs"]
mod tests;
