//! Why a command failed. Each kind writes its message alone as the error line; the kind decides
//! whether the line also reaches `--log`.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{IntoError as _, Location, Snafu};

/// A failed command of the runtime.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    /// A command line the runtime does not take, or a bad container ID.
    #[snafu(display("{message}"))]
    Usage {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A property or a request that the sentry cannot honor; the message names the property.
    #[snafu(display("{message}"))]
    Refused {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The container's status does not allow the command.
    #[snafu(display("{message}"))]
    State {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// No directory, or a directory with no record.
    #[snafu(display("container {id} does not exist"))]
    Missing {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A failed call of the guest kernel: what the runtime did, then the system's error text.
    #[snafu(display("{what}: {}", system_text(error)))]
    Io {
        what: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A JSON input that does not parse: what the runtime read, then the parser's error.
    #[snafu(display("{what}: {error}"))]
    Json {
        what: String,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A request the sentry answered with an error or another reply, or a closed connection.
    #[snafu(display("the sentry: {message}"))]
    Sentry {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// Whether the error line also goes to `--log`: every kind but a usage error.
    pub fn reaches_log(&self) -> bool {
        !matches!(self, Error::Usage { .. })
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(match self {
            Error::Usage { .. } | Error::Json { .. } => InternalCode::InvalidRequest,
            Error::Refused { .. } => InternalCode::Unsupported,
            Error::State { .. } => InternalCode::Conflict,
            Error::Missing { .. } => InternalCode::NotHere,
            Error::Io { .. } => InternalCode::StartFailed,
            Error::Sentry { .. } => InternalCode::GuestNotReady,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The system's text of an error, without the `(os error N)` that the standard library adds.
pub fn system_text(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_owned(),
        _ => text,
    }
}

/// The system's text of an errno.
pub fn errno_text(errno: i32) -> String {
    system_text(&std::io::Error::from_raw_os_error(errno))
}

/// A usage error.
pub(crate) fn usage(message: impl Into<String>) -> Error {
    UsageSnafu {
        message: message.into(),
    }
    .build()
}

/// A refusal that names the property.
pub(crate) fn refused(message: impl Into<String>) -> Error {
    RefusedSnafu {
        message: message.into(),
    }
    .build()
}

/// A status that does not allow the command.
pub(crate) fn state(message: impl Into<String>) -> Error {
    StateSnafu {
        message: message.into(),
    }
    .build()
}

/// A failed call of the guest kernel.
pub(crate) fn io(what: impl Into<String>, error: std::io::Error) -> Error {
    IoSnafu { what: what.into() }.into_error(error)
}

/// A failed exchange with the sentry.
pub(crate) fn sentry(message: impl Into<String>) -> Error {
    SentrySnafu {
        message: message.into(),
    }
    .build()
}

/// A missing container.
pub(crate) fn missing(id: &str) -> Error {
    MissingSnafu { id }.build()
}

/// Wraps a failed call with what the runtime did.
pub(crate) trait IoContext<T> {
    fn io_context(self, what: impl FnOnce() -> String) -> Result<T, Error>;
}

impl<T> IoContext<T> for Result<T, std::io::Error> {
    fn io_context(self, what: impl FnOnce() -> String) -> Result<T, Error> {
        self.map_err(|error| io(what(), error))
    }
}

impl<T> IoContext<T> for Result<T, rustix::io::Errno> {
    fn io_context(self, what: impl FnOnce() -> String) -> Result<T, Error> {
        self.map_err(|errno| io(what(), errno.into()))
    }
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
