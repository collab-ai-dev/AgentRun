//! Why the gateway does not start.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the gateway's configuration, assets or listeners are refused.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot read {}", path.display()))]
    Read {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the configuration does not parse"))]
    Parse {
        #[snafu(source)]
        error: toml::de::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the setting {key} is invalid: {reason}"))]
    Setting {
        key: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the assets in {} are invalid: {reason}", dir.display()))]
    Assets {
        dir: PathBuf,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot build the owner client"))]
    OwnerClient {
        #[snafu(source)]
        error: agentrun_sdk::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot listen"))]
    Listen {
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot serve metrics"))]
    Metrics {
        source: agentrun_telemetry::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the listener failed"))]
    Serve {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Listen { source, .. } => source.status_code(),
            Error::Metrics { source, .. } => source.status_code(),
            Error::OwnerClient { error, .. } => error.status_code(),
            Error::Read { .. } | Error::Serve { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            Error::Parse { .. } | Error::Setting { .. } | Error::Assets { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = Error> = std::result::Result<T, E>;
