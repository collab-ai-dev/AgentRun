//! The Firecracker driver's own error, carried inside a [`DriverError`] with the disposition the
//! driver classified: a caller never infers a disposition from the cause.

use std::any::Any;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{BoxError, Disposition, ErrorExt, InternalCode, StatusCode};
use agentrun_vmm_driver::DriverError;
use snafu::{Location, Snafu};

/// What went wrong between the driver and its VMM or its host.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum FirecrackerError {
    /// The VMM answered the request with an error.
    #[snafu(display("{call}: the VMM answered {status}: {fault}"))]
    Fault {
        call: &'static str,
        status: u16,
        fault: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The API socket did not take a connection.
    #[snafu(display("{call}: the API socket {} takes no connection", path.display()))]
    Connect {
        call: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The HTTP exchange failed before an answer.
    #[snafu(display("{call}: the exchange with the VMM failed"))]
    Exchange {
        call: &'static str,
        #[snafu(source)]
        error: hyper::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The request could not be built.
    #[snafu(display("{call}: the request cannot be built"))]
    Request {
        call: &'static str,
        #[snafu(source)]
        error: http::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VMM did not answer within the request's bound.
    #[snafu(display("{call}: no answer within {} ms", waited.as_millis()))]
    NoAnswer {
        call: &'static str,
        waited: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    /// An answer or a body does not decode.
    #[snafu(display("{what} does not decode"))]
    Json {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A blocking call came from a thread of the async runtime, which it would stall.
    #[snafu(display("{call}: a blocking VMM call from a thread of the async runtime"))]
    OnRuntimeThread {
        call: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// A call to the host failed.
    #[snafu(display("{what}"))]
    Host {
        what: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A file of the formats the engine owns refuses.
    #[snafu(display("{what}"))]
    Format {
        what: String,
        source: agentrun_cow::FormatError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A disk chain step refused or failed.
    #[snafu(display("{what}"))]
    Chain {
        what: String,
        source: agentrun_chains::ChainError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A rule of the driver refuses.
    #[snafu(display("{reason}"))]
    Refused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl FirecrackerError {
    /// A host failure described by `what`.
    pub(crate) fn host(what: impl Into<String>, error: io::Error) -> Self {
        snafu::IntoError::into_error(HostSnafu { what: what.into() }, error)
    }

    /// A refusal for `reason`.
    pub(crate) fn refused(reason: impl Into<String>) -> Self {
        RefusedSnafu {
            reason: reason.into(),
        }
        .build()
    }

    /// The VMM's own answer, where the error is one.
    pub fn fault(&self) -> Option<(u16, &str)> {
        match self {
            FirecrackerError::Fault { status, fault, .. } => Some((*status, fault)),
            _ => None,
        }
    }

    /// Whether the VMM answered at all: a fault is an answer; a connection, an exchange or a
    /// bound that failed is not.
    pub fn answered(&self) -> bool {
        matches!(self, FirecrackerError::Fault { .. })
    }

    /// Classifies the error for the driver: the operation and the disposition.
    pub(crate) fn into_driver(
        self,
        operation: &'static str,
        disposition: Disposition,
    ) -> DriverError {
        DriverError::Backend {
            operation,
            disposition,
            source: BoxError::new(self),
            location: snafu::location!(),
        }
    }
}

impl ErrorExt for FirecrackerError {
    fn status_code(&self) -> StatusCode {
        match self {
            FirecrackerError::Format { source, .. } => source.status_code(),
            FirecrackerError::Chain { source, .. } => source.status_code(),
            FirecrackerError::Refused { .. } => StatusCode::Internal(InternalCode::Unsupported),
            _ => StatusCode::Internal(InternalCode::VmmFailed),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of a step of the driver.
pub type Result<T, E = FirecrackerError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
