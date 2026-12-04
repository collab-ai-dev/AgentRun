//! Why a reading or a read-ahead failed.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a reading of a memory cgroup, or a read-ahead of a program, failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the value of `{key}` is not a decimal number"))]
    Number {
        key: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a limit is a decimal number or `max`"))]
    Limit {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read ahead the program"))]
    ReadAhead {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system has no read-ahead advice"))]
    Unsupported {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            _ => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
