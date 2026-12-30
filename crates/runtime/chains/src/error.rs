//! The error of the node's chain operations.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_block_sys::BlockError;
use agentrun_cow::{EngineError, FormatError};
use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode};
use snafu::{Location, Snafu};

/// A failed or refused chain operation.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ChainError {
    #[snafu(display("{op} of {path:?} failed"))]
    Io {
        op: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a delta file operation failed"))]
    Delta {
        source: EngineError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a file breaks its format"))]
    Format {
        source: FormatError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a copy by data extents failed"))]
    Copy {
        source: BlockError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the served device is not the one its descriptor names"))]
    Device {
        source: BlockError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "the chain holds {sealed} sealed deltas and its writer: a cut passes the depth limit"
    ))]
    ChainFull {
        sealed: usize,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a fold was given up: nobody has a use for what it saves"))]
    FoldLeft {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{path:?} has as many hard links as its filesystem allows"))]
    LinkLimit {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the drive update failed"))]
    Update {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the writer {name} is not sealed after the drive update: the cut is undone"))]
    NotSealed {
        name: String,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "drive {drive} has an open move to a new writer that is not settled: {reason}"
    ))]
    Unsettled {
        drive: u32,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a sweep left a name behind: {reason}"))]
    Sweep {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("refused: {reason}"))]
    Refused {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{what} of a version store cannot be read or written: {reason}"))]
    Record {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{name:?} is not a valid name: {reason}"))]
    Name {
        name: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ChainError {
    /// The OS error number of a failed call, if the failure carries one.
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            ChainError::Io { error, .. } => error.raw_os_error(),
            ChainError::Delta { source, .. } => source.raw_os_error(),
            ChainError::Copy { source, .. } | ChainError::Device { source, .. } => {
                source.raw_os_error()
            }
            _ => None,
        }
    }

    fn is_no_space(&self) -> bool {
        self.raw_os_error().is_some_and(|errno| {
            errno == rustix::io::Errno::NOSPC.raw_os_error()
                || errno == rustix::io::Errno::DQUOT.raw_os_error()
        })
    }
}

impl ErrorExt for ChainError {
    fn status_code(&self) -> StatusCode {
        match self {
            ChainError::Delta { source, .. } => source.status_code(),
            ChainError::Format { source, .. } => source.status_code(),
            ChainError::Copy { source, .. } | ChainError::Device { source, .. } => {
                source.status_code()
            }
            ChainError::Update { source, .. } => source.status_code(),
            ChainError::Io { .. } if self.is_no_space() => {
                StatusCode::Internal(InternalCode::RootFull)
            }
            ChainError::Io { .. } | ChainError::Sweep { .. } => {
                StatusCode::Internal(InternalCode::BackingFailed)
            }
            ChainError::ChainFull { .. } => StatusCode::Internal(InternalCode::ChainFull),
            // A typed, retryable refusal: placement steers the template's work elsewhere.
            ChainError::LinkLimit { .. } => StatusCode::Internal(InternalCode::CapacityUnavailable),
            ChainError::NotSealed { .. }
            | ChainError::Unsettled { .. }
            | ChainError::FoldLeft { .. }
            | ChainError::Refused { .. }
            | ChainError::Record { .. } => StatusCode::Internal(InternalCode::Conflict),
            ChainError::Name { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of every chain operation.
pub type Result<T, E = ChainError> = std::result::Result<T, E>;

/// Whether `error` is `errno`.
pub(crate) fn is_errno(error: &io::Error, errno: rustix::io::Errno) -> bool {
    error.raw_os_error() == Some(errno.raw_os_error())
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
