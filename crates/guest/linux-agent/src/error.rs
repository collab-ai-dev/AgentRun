//! Why the agent could not start, or a step of the Linux platform failed.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the agent could not start, or a step of the platform failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the kernel command line is refused"))]
    Boot {
        source: agentrun_guest_wire::Error,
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

    #[snafu(display("the network init failed at {step}"))]
    Network {
        step: String,
        source: agentrun_rtnl::Error,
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
            Error::Network { source, .. } => source.status_code(),
            Error::Boot { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            Error::System { .. } => StatusCode::Internal(InternalCode::StartFailed),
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

/// The error of a rustix call made for `action`.
#[cfg(target_os = "linux")]
pub(crate) fn errno(action: impl Into<String>) -> impl FnOnce(rustix::io::Errno) -> Error {
    let action = action.into();
    move |errno| SystemSnafu { action }.into_error(std::io::Error::from(errno))
}

use snafu::IntoError as _;
