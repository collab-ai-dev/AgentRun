//! Why the helper refused a request, and the exit status each refusal ends with.

use std::any::Any;

use agentrun_desktop_protocol::HelperExit;
use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the helper refused a request.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot read the request from standard input"))]
    Stdin {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no whole request arrived within {deadline_ms} ms"))]
    Deadline {
        deadline_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the request is refused"))]
    Request {
        source: agentrun_desktop_protocol::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the answer is refused"))]
    Answer {
        source: agentrun_desktop_protocol::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the helper holds no {grant} grant"))]
    NoGrant {
        grant: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the application did not answer its accessibility messages: {action}"))]
    Busy {
        action: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {action}: accessibility error {code}"))]
    Accessibility {
        action: String,
        code: i32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{reason}"))]
    Element {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the answer"))]
    Stdout {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system cannot {action}"))]
    Unsupported {
        action: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// The exit status this refusal ends the helper with: 75 where an application was busy, so
    /// the SDK answers the retryable `accessibility_busy`; 1 for any other.
    pub fn exit(&self) -> HelperExit {
        match self {
            Error::Busy { .. } => HelperExit::Busy,
            _ => HelperExit::Refused,
        }
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Request { source, .. } | Error::Answer { source, .. } => source.status_code(),
            Error::Busy { .. } | Error::Stdout { .. } => {
                StatusCode::Internal(InternalCode::GuestNotReady)
            }
            Error::NoGrant { .. } | Error::Unsupported { .. } => {
                StatusCode::Internal(InternalCode::Unsupported)
            }
            Error::Accessibility { .. } | Error::Element { .. } => {
                StatusCode::Internal(InternalCode::Conflict)
            }
            Error::Stdin { .. } | Error::Deadline { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
