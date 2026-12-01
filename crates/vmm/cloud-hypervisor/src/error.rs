//! The errors of a call to Cloud Hypervisor's API, and what each says of the call's effect.
//!
//! A call either never reached the VMM (it could not connect, or no byte was sent), was refused
//! by the VMM (a 4xx answer: the request did nothing), failed in the VMM (a 5xx answer), or ended
//! with no answer (a timeout, a closed connection, an answer the client cannot read). Only the
//! first two say for certain that nothing changed; the driver maps each to a disposition by what
//! the operation does ([`crate::disposition`]).

use std::any::Any;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{
    BoxError, Disposition, ErrorExt, InternalCode, StatusCode, stack_trace_debug,
};
use agentrun_vmm_driver::DriverError;
use snafu::{Location, Snafu};

/// A failed call to the VMM's API, or a failed step of the driver's own.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum ChError {
    /// The API socket cannot be reached: nothing was sent.
    #[snafu(display("cannot connect to the API socket {}", path.display()))]
    Connect {
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The request could not be written whole.
    #[snafu(display("cannot send {endpoint} ({sent} of {total} bytes sent)"))]
    Send {
        endpoint: String,
        sent: usize,
        total: usize,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The answer could not be read.
    #[snafu(display("cannot read the answer of {endpoint}"))]
    Receive {
        endpoint: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// No answer came within the call's bound.
    #[snafu(display("{endpoint} did not answer within {} ms", waited.as_millis()))]
    Timeout {
        endpoint: String,
        waited: Duration,
        /// Whether any byte of the request was sent.
        sent: bool,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VMM closed the connection before it answered.
    #[snafu(display("the VMM closed the connection before it answered {endpoint}"))]
    NoAnswer {
        endpoint: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The answer is not HTTP the client reads.
    #[snafu(display("the answer of {endpoint} is malformed: {reason}"))]
    Malformed {
        endpoint: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VMM answered with an error status.
    #[snafu(display("{endpoint} answered {status}: {body}"))]
    Status {
        endpoint: String,
        status: u16,
        body: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A request body cannot be encoded, or an answer's body decoded.
    #[snafu(display("the body of {endpoint} is not the JSON the call names"))]
    Json {
        endpoint: String,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A request lends more descriptors than one message carries.
    #[snafu(display("{endpoint} lends {count} descriptors, above {max}"))]
    Descriptors {
        endpoint: String,
        count: usize,
        max: usize,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ChError {
    /// Whether the request may have reached the VMM: false only where the client knows that no
    /// byte left it.
    pub fn maybe_delivered(&self) -> bool {
        match self {
            ChError::Connect { .. } | ChError::Json { .. } | ChError::Descriptors { .. } => false,
            ChError::Send { sent, .. } => *sent > 0,
            ChError::Timeout { sent, .. } => *sent,
            ChError::Receive { .. }
            | ChError::NoAnswer { .. }
            | ChError::Malformed { .. }
            | ChError::Status { .. } => true,
        }
    }

    /// The answer's status, where the VMM answered.
    pub fn status(&self) -> Option<u16> {
        match self {
            ChError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Whether the VMM refused the request (a 4xx answer): the request did nothing.
    pub fn refused(&self) -> bool {
        self.status()
            .is_some_and(|status| (400..500).contains(&status))
    }

    /// Whether the call is known to have changed nothing: it never reached the VMM, or the VMM
    /// refused it.
    pub fn changed_nothing(&self) -> bool {
        !self.maybe_delivered() || self.refused()
    }

    /// Whether the VMM's socket refuses connections or is gone: the process no longer serves.
    pub fn unreachable(&self) -> bool {
        matches!(self, ChError::Connect { .. })
    }

    /// Whether the call ran out of time.
    pub fn timed_out(&self) -> bool {
        matches!(self, ChError::Timeout { .. })
    }

    /// The driver's error of `operation` with this cause and `disposition`.
    pub fn into_driver(self, operation: &'static str, disposition: Disposition) -> DriverError {
        backend_error(operation, disposition, self)
    }
}

impl ErrorExt for ChError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::VmmFailed)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The driver's error of a backend failure: `operation` failed with `disposition` because of
/// `cause`.
pub fn backend_error(
    operation: &'static str,
    disposition: Disposition,
    cause: impl ErrorExt + 'static,
) -> DriverError {
    DriverError::Backend {
        operation,
        disposition,
        source: BoxError::new(cause),
        location: snafu::location!(),
    }
}

/// The result of a call to the API.
pub type ApiResult<T> = std::result::Result<T, ChError>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
