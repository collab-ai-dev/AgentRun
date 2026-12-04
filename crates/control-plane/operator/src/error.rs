//! The operator's errors.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// The operator's failures.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum OperatorError {
    /// A call to the Kubernetes API failed.
    #[snafu(display("the Kubernetes API refused {what}"))]
    Kube {
        what: &'static str,
        #[snafu(source)]
        error: kube::Error,
        #[snafu(implicit)]
        location: Location,
    },
    /// A resource lacks what every stored resource has.
    #[snafu(display("the resource has no {what}"))]
    Missing {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    /// A setting is invalid.
    #[snafu(display("invalid setting: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    /// A resource definition does not encode.
    #[snafu(display("a resource definition does not encode: {reason}"))]
    Encode {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for OperatorError {
    fn status_code(&self) -> StatusCode {
        match self {
            OperatorError::Kube { .. } => StatusCode::Public(PublicCode::OwnerUnavailable.answer()),
            OperatorError::Missing { .. } | OperatorError::Config { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            OperatorError::Encode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The operator's result.
pub type Result<T, E = OperatorError> = std::result::Result<T, E>;
