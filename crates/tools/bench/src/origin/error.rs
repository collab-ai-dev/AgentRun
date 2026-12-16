//! The cold-cell bench's errors and its exit codes.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// The run passed.
pub const EXIT_PASSED: u8 = 0;
/// A check of the run failed: a restore, a read-back or a probe answered wrong.
pub const EXIT_CHECK_FAILED: u8 = 1;
/// The flags were refused.
pub const EXIT_USAGE: u8 = 2;
/// The run failed before it had a number.
pub const EXIT_FAILED: u8 = 3;

/// An error that ends a cold-cell run.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum OriginError {
    #[snafu(display("{message}"))]
    Usage {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read {}", path.display()))]
    ReadFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {reason}"))]
    Node {
        what: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} took more than {secs} s"))]
    Timeout {
        what: String,
        secs: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {reason}"))]
    Check {
        what: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl OriginError {
    /// The process's exit code for the error.
    pub const fn exit_code(&self) -> u8 {
        match self {
            OriginError::Usage { .. } => EXIT_USAGE,
            OriginError::Check { .. } => EXIT_CHECK_FAILED,
            _ => EXIT_FAILED,
        }
    }
}

impl ErrorExt for OriginError {
    fn status_code(&self) -> StatusCode {
        match self {
            OriginError::Usage { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            _ => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The cold-cell bench's result.
pub type Result<T, E = OriginError> = std::result::Result<T, E>;

/// A node error of `what`.
pub fn node(what: impl Into<String>, reason: impl ToString) -> OriginError {
    NodeSnafu {
        what: what.into(),
        reason: reason.to_string(),
    }
    .build()
}

/// A failed check of `what`.
pub fn check(what: impl Into<String>, reason: impl ToString) -> OriginError {
    CheckSnafu {
        what: what.into(),
        reason: reason.to_string(),
    }
    .build()
}
