//! The errors of a run.

use std::any::Any;

use agentrun_error::{BoxError, ErrorExt, PublicCode, StatusCode};
use snafu::{IntoError, Location, Snafu};

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// An error that ends a run without a report.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub(crate) enum Error {
    #[snafu(display("{reason}"))]
    Flags {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {error}"))]
    Io {
        what: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {error}"))]
    Json {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} failed: {said}"))]
    Tool {
        what: String,
        said: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {source}"))]
    Part {
        what: &'static str,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(match self {
            Error::Flags { .. } => PublicCode::InvalidRequest.answer(),
            _ => PublicCode::Internal.answer(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Refuses the flags.
pub(crate) fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    FlagsSnafu { reason }.fail()
}

/// An error of a part the bench is composed of.
pub(crate) fn part<E>(what: &'static str) -> impl Fn(E) -> Error
where
    E: ErrorExt + Send + Sync + 'static,
{
    move |error| PartSnafu { what }.into_error(BoxError::new(error))
}
