//! The errors of the export to files.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// An error of the export of a registry to files.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the metrics file {} is not an absolute path", path.display()))]
    RelativePath {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the exit file and the periodic file are both {}", path.display()))]
    SamePath {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the periodic export runs every {interval_secs} s; the interval is at least {minimum} s"
    ))]
    IntervalTooShort {
        interval_secs: u64,
        minimum: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the metrics file {} has no parent directory", path.display()))]
    NoParent {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot create the directory {}", path.display()))]
    CreateDirectory {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the metrics file {}", path.display()))]
    WriteFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot rename {} to {}", from.display(), to.display()))]
    RenameFile {
        from: PathBuf,
        to: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot start the periodic export thread"))]
    SpawnThread {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the periodic export thread ended in a panic"))]
    ThreadPanicked {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::RelativePath { .. }
            | Error::SamePath { .. }
            | Error::IntervalTooShort { .. }
            | Error::NoParent { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::CreateDirectory { .. }
            | Error::WriteFile { .. }
            | Error::RenameFile { .. }
            | Error::SpawnThread { .. }
            | Error::ThreadPanicked { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
