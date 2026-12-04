//! The errors of a guest bench.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// An error that stops a probe, a load or a server.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub(crate) enum Error {
    #[snafu(display("the arguments are invalid: {reason}"))]
    Arguments {
        reason: String,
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

    #[snafu(display("no packet left before the budget of {budget_ms} ms"))]
    Budget {
        budget_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write a report line"))]
    Report {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Arguments { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::Io { .. } | Error::Budget { .. } | Error::Report { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;
