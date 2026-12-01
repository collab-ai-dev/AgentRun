//! The errors of scheduling values and their state machines.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SchedulingError {
    #[snafu(display("invalid {what}: {reason}"))]
    Invalid {
        what: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid {what}"))]
    Identity {
        what: &'static str,
        source: IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{machine} cannot move from {from} to {to}"))]
    IllegalTransition {
        machine: &'static str,
        from: &'static str,
        to: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} overflows"))]
    Overflow {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no such {what}"))]
    UnknownOperation {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for SchedulingError {
    fn status_code(&self) -> StatusCode {
        match self {
            SchedulingError::Invalid { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            SchedulingError::Identity { source, .. } => source.status_code(),
            // A move the state machine forbids is a lost compare-and-set: a conflict.
            SchedulingError::IllegalTransition { .. }
            | SchedulingError::Overflow { .. }
            | SchedulingError::UnknownOperation { .. } => {
                StatusCode::Internal(InternalCode::Conflict)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = SchedulingError> = std::result::Result<T, E>;

pub(crate) fn invalid<T>(what: &'static str, reason: &'static str) -> Result<T> {
    InvalidSnafu { what, reason }.fail()
}
