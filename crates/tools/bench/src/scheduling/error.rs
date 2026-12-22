//! The errors of a scheduling run.

use std::any::Any;

use agentrun_error::{BoxError, ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// Why a run ended without a result.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub(crate) enum Error {
    #[snafu(display("{what}: {why}"))]
    Config {
        what: &'static str,
        why: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} did not happen within {within_ms} ms"))]
    Waited {
        what: &'static str,
        within_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} failed"))]
    Io {
        what: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} failed"))]
    Json {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} failed"))]
    Part {
        what: &'static str,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a check of the run failed: {}", failed.join("; ")))]
    Checks {
        failed: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },
}

/// A run's result.
pub(crate) type Result<T> = std::result::Result<T, Error>;

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Config { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            _ => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Refuses a configuration.
pub(crate) fn refuse<T>(what: &'static str, why: impl Into<String>) -> Result<T> {
    ConfigSnafu {
        what,
        why: why.into(),
    }
    .fail()
}
