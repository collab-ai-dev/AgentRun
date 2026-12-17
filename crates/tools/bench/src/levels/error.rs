//! The levels bench's errors and its exit codes.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// The run passed, within its baseline where one was named.
pub const EXIT_PASSED: u8 = 0;
/// A level's metric was slower than its baseline's band, or missing.
pub const EXIT_REGRESSED: u8 = 1;
/// The flags were refused.
pub const EXIT_USAGE: u8 = 2;
/// The run failed: its first error aborted it.
pub const EXIT_FAILED: u8 = 3;
/// `--require-authoritative`, and the run does not count.
pub const EXIT_NOT_AUTHORITATIVE: u8 = 4;
/// `--require-target`, and the level's p50 missed its target.
pub const EXIT_TARGET_MISSED: u8 = 5;

/// An error that ends a levels run.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum LevelsError {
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

    #[snafu(display("the report: {reason}"))]
    Report {
        reason: String,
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

    #[snafu(display("the baseline {}: {reason}", path.display()))]
    Baseline {
        path: PathBuf,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl LevelsError {
    /// The process's exit code for the error.
    pub const fn exit_code(&self) -> u8 {
        match self {
            LevelsError::Usage { .. } => EXIT_USAGE,
            _ => EXIT_FAILED,
        }
    }
}

impl ErrorExt for LevelsError {
    fn status_code(&self) -> StatusCode {
        match self {
            LevelsError::Usage { .. } | LevelsError::Baseline { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            _ => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The levels bench's result.
pub type Result<T, E = LevelsError> = std::result::Result<T, E>;
