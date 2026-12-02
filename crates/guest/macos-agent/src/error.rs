//! Why the agent could not start.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the agent could not start.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot {action}"))]
    System {
        action: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent disk cannot be laid out: {reason}"))]
    Disk {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system cannot {action}"))]
    Unsupported {
        action: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            Error::Disk { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::System { .. } => StatusCode::Internal(InternalCode::StartFailed),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The error of a system call made for `action`.
pub(crate) fn system(action: impl Into<String>) -> impl FnOnce(std::io::Error) -> Error {
    use snafu::IntoError as _;
    let action = action.into();
    move |error| SystemSnafu { action }.into_error(error)
}
