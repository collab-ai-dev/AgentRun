//! Why a netlink request failed.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a netlink request could not be built, sent or acknowledged.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the request is invalid: {reason}"))]
    Invalid {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the netlink socket failed"))]
    Socket {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the kernel refused {request} with errno {errno}{}",
        reason.as_ref().map(|reason| format!(" ({reason})")).unwrap_or_default()
    ))]
    Kernel {
        request: &'static str,
        errno: i32,
        /// What the kernel says of it, where it does.
        reason: Option<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel did not answer {request} in time"))]
    Unanswered {
        request: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel's reply is malformed: {reason}"))]
    Reply {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system has no rtnetlink"))]
    Unsupported {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Invalid { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            _ => StatusCode::Internal(InternalCode::NetworkUnavailable),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
