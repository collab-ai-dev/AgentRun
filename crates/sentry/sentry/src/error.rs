//! Why the sentry did not start: a command line it does not take, a step of the start that
//! failed, or a failed call of the guest kernel.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A failed start.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    /// A command line the sentry does not take: one line on standard error, status 1.
    #[snafu(display("{message}"))]
    Usage {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A step of the start that cannot go on: the `start failed` record, status 1.
    #[snafu(display("{message}"))]
    Start {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A call of the guest kernel that failed: what the sentry did, then the errno.
    #[snafu(display("{what}: errno {errno}"))]
    Sys {
        what: String,
        errno: i32,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// The message the `start failed` record or the error line carries.
    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(match self {
            Error::Usage { .. } => InternalCode::InvalidRequest,
            Error::Start { .. } | Error::Sys { .. } => InternalCode::StartFailed,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A usage error.
pub fn usage(message: impl Into<String>) -> Error {
    UsageSnafu {
        message: message.into(),
    }
    .build()
}

/// A start failure.
pub fn start(message: impl Into<String>) -> Error {
    StartSnafu {
        message: message.into(),
    }
    .build()
}

/// A failed call.
pub fn sys(what: impl Into<String>, errno: i32) -> Error {
    SysSnafu {
        what: what.into(),
        errno,
    }
    .build()
}
