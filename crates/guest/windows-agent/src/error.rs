//! Why the agent service could not start, or a step of it failed.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{IntoError, Location, Snafu};

/// Why the service could not start, install or serve.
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

    #[snafu(display("the wire refused a frame"))]
    Wire {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {action}: Winsock error {code}"))]
    Listen {
        action: String,
        code: i32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the listeners did not bind within {seconds} s; the last attempt could not {action}: \
         Winsock error {code}"
    ))]
    ListenTimeout {
        seconds: u64,
        action: String,
        code: i32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the service {name} is {state}; only a stopped service is updated"))]
    ServiceRunning {
        name: String,
        state: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system cannot {action}"))]
    Unsupported {
        action: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent disk is refused: {reason}"))]
    Disk {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Wire { source, .. } => source.status_code(),
            Error::ServiceRunning { .. } => StatusCode::Internal(InternalCode::Conflict),
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            Error::Disk { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::System { .. } | Error::Listen { .. } | Error::ListenTimeout { .. } => {
                StatusCode::Internal(InternalCode::StartFailed)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The error of a system call made for `action`.
pub(crate) fn system(action: impl Into<String>) -> impl FnOnce(std::io::Error) -> Error {
    let action = action.into();
    move |error| SystemSnafu { action }.into_error(error)
}
