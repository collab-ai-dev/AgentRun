//! The density bench's errors and its exit codes.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// The run held what it was asked for, or the comparison held.
pub const EXIT_PASSED: u8 = 0;
/// A check failed: a create, a leak, a run that was stopped, or a comparison past its limit.
pub const EXIT_CHECK_FAILED: u8 = 1;
/// The flags or the files were refused.
pub const EXIT_USAGE: u8 = 2;
/// The comparison could not decide.
pub const EXIT_UNDECIDED: u8 = 3;

/// An error that ends the bench before it has a figure.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum DensityError {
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

    #[snafu(display("cannot write {}", path.display()))]
    WriteFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{}: {reason}", path.display()))]
    BadFile {
        path: PathBuf,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for DensityError {
    fn status_code(&self) -> StatusCode {
        match self {
            DensityError::Usage { .. } | DensityError::BadFile { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            DensityError::ReadFile { .. } | DensityError::WriteFile { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The density bench's result.
pub type Result<T, E = DensityError> = std::result::Result<T, E>;
