//! Why the desktop helper refused a request.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{IntoError, Location, Snafu};

/// Why a request was refused. Every refusal exits with status 1.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the request is refused"))]
    Request {
        source: agentrun_desktop_protocol::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no request arrived on standard input within {seconds} s"))]
    RequestDeadline {
        seconds: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the desktop refuses: {reason}"))]
    Refused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {action}"))]
    System {
        action: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ownership record is unreadable"))]
    Record {
        #[snafu(source)]
        error: serde_json::Error,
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
            Error::Request { source, .. } => source.status_code(),
            Error::RequestDeadline { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::Refused { .. } => StatusCode::Internal(InternalCode::Conflict),
            Error::System { .. } | Error::Record { .. } => {
                StatusCode::Internal(InternalCode::StartFailed)
            }
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A refusal for `reason`.
pub(crate) fn refused(reason: impl Into<String>) -> Error {
    RefusedSnafu {
        reason: reason.into(),
    }
    .build()
}

/// The error of a system call made for `action`.
pub fn system(action: impl Into<String>) -> impl FnOnce(std::io::Error) -> Error {
    let action = action.into();
    move |error| SystemSnafu { action }.into_error(error)
}
