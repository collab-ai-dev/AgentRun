//! The placement wire's error.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use agentrun_scheduling::SchedulingError;
use snafu::{Location, Snafu};

/// Why a placement message is refused.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("malformed {what}: {reason}"))]
    Malformed {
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

    #[snafu(display("invalid scheduling value"))]
    Scheduling {
        source: SchedulingError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid fact plane value"))]
    Facts {
        source: agentrun_fact_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Malformed { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::Identity { source, .. } => source.status_code(),
            Error::Scheduling { source, .. } => source.status_code(),
            Error::Facts { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the placement wire's checks.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn malformed<T>(what: &'static str, reason: &'static str) -> Result<T> {
    MalformedSnafu { what, reason }.fail()
}
