//! The errors of a run.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// An error that stops a run before its report is written.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub(crate) enum Error {
    #[snafu(display("no case has the ID `{id}`; --list names every case"))]
    UnknownCase {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the report as JSON"))]
    SerializeReport {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the report to {}", path.display()))]
    WriteReport {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the report to standard output"))]
    WriteStdout {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::UnknownCase { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::SerializeReport { .. }
            | Error::WriteReport { .. }
            | Error::WriteStdout { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
