//! The errors of this crate.

use std::any::Any;
use std::time::Duration;

use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// An error of a read.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ReadError {
    #[snafu(display(
        "a read of {length} bytes at {offset} passes the end of {object} ({size} bytes)"
    ))]
    OutOfRange {
        object: String,
        offset: u64,
        length: u64,
        size: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{object} is unavailable: {reason}"))]
    Unavailable {
        object: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a read of {object} passed its deadline of {after:?}"))]
    DeadlineExceeded {
        object: String,
        after: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a local read of {object} failed"))]
    Local {
        object: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a source of {object} failed"))]
    Source {
        object: String,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a blocking read was asked on a current-thread runtime's thread"))]
    OnRuntimeThread {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the broker's runtime ended before a blocking read was answered"))]
    RuntimeGone {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the broker's configuration is refused: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("discovery data is refused: {reason}"))]
    Discovery {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for ReadError {
    fn status_code(&self) -> StatusCode {
        match self {
            ReadError::OutOfRange { .. } => StatusCode::Internal(InternalCode::ArtifactUnavailable),
            ReadError::Unavailable { .. } | ReadError::DeadlineExceeded { .. } => {
                StatusCode::Internal(InternalCode::RemoteUnavailable)
            }
            ReadError::Local { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            ReadError::Source { source, .. } => source.status_code(),
            ReadError::OnRuntimeThread { .. }
            | ReadError::RuntimeGone { .. }
            | ReadError::Config { .. }
            | ReadError::Discovery { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn is_retryable(&self) -> bool {
        matches!(
            self,
            ReadError::Unavailable { .. } | ReadError::DeadlineExceeded { .. }
        ) || matches!(self, ReadError::Source { source, .. } if source.is_retryable())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = ReadError> = std::result::Result<T, E>;
