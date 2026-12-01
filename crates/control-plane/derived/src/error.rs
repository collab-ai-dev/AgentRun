//! The errors of the derived state. Every one costs availability or freshness, never ownership,
//! termination or authorization: a caller degrades by its call's rule.

use std::any::Any;

use agentrun_error::{Condition, ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// An error of the derived state.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum DerivedError {
    /// The derived state is not reachable yet, or any more.
    #[snafu(display("the derived state is unavailable: {reason}"))]
    Unavailable {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A call ran past its deadline.
    #[snafu(display("a derived state call ran past {deadline_ms} ms"))]
    TimedOut {
        deadline_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The configuration is invalid; a process refuses to start with it.
    #[snafu(display("invalid derived state configuration: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A stored value does not decode.
    #[snafu(display("a stored {what} does not decode: {detail}"))]
    Corrupt {
        what: &'static str,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A value to store is invalid.
    #[snafu(display("an invalid {what}: {detail}"))]
    Invalid {
        what: &'static str,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The client of the derived state's store failed.
    #[snafu(display("the derived state's client failed"))]
    Client {
        #[snafu(source)]
        error: Box<dyn std::error::Error + Send + Sync>,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The result of a derived state call.
pub type Result<T, E = DerivedError> = std::result::Result<T, E>;

impl DerivedError {
    /// Whether the same call may succeed later.
    pub fn retryable(&self) -> bool {
        match self {
            DerivedError::Unavailable { .. }
            | DerivedError::TimedOut { .. }
            | DerivedError::Client { .. } => true,
            DerivedError::Config { .. }
            | DerivedError::Corrupt { .. }
            | DerivedError::Invalid { .. } => false,
        }
    }
}

impl ErrorExt for DerivedError {
    fn status_code(&self) -> StatusCode {
        match self {
            DerivedError::Invalid { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            DerivedError::Config { .. } | DerivedError::Corrupt { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            _ => {
                StatusCode::Public(PublicCode::Internal.answer_when(Condition::RetryableDependency))
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
