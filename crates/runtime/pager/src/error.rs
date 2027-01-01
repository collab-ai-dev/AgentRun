//! The errors of the pager.

use std::any::Any;
use std::io;
use std::time::Duration;

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A failed or refused step of the pager.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PagerError {
    #[snafu(display("{what} is refused: {reason}"))]
    Refused {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{op} failed"))]
    Io {
        op: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a read of generation {generation} failed"))]
    Read {
        generation: usize,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a generation's object is refused"))]
    Format {
        source: agentrun_artifact_format::FormatError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a fault passed its deadline of {deadline:?}"))]
    Deadline {
        deadline: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not supported here"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for PagerError {
    fn status_code(&self) -> StatusCode {
        match self {
            PagerError::Refused { .. } => StatusCode::Internal(InternalCode::NotRestorable),
            PagerError::Io { .. } | PagerError::Deadline { .. } => {
                StatusCode::Internal(InternalCode::BackingFailed)
            }
            PagerError::Read { source, .. } => source.status_code(),
            PagerError::Format { source, .. } => source.status_code(),
            PagerError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
        }
    }

    fn is_retryable(&self) -> bool {
        matches!(self, PagerError::Read { source, .. } if source.is_retryable())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl PagerError {
    /// A refusal of `what` for `reason`.
    pub(crate) fn refused(what: &'static str, reason: impl Into<String>) -> Self {
        RefusedSnafu {
            what,
            reason: reason.into(),
        }
        .build()
    }
}

/// The result of the pager.
pub type Result<T, E = PagerError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
