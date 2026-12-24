//! The fact wire's error.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use agentrun_scheduling::SchedulingError;
use snafu::{Location, Snafu};

use crate::consumer::GAP_BEATS;
use crate::state::Gap;

/// Why a peer's message is refused.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the opening message carries no contract version"))]
    NoVersion {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer speaks major {peer}; this end speaks major {ours}"))]
    OtherMajor {
        ours: u32,
        peer: u32,
        #[snafu(implicit)]
        location: Location,
    },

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

    #[snafu(display("cannot decode the {what}"))]
    Decode {
        what: &'static str,
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot inflate or deflate a compressed fact"))]
    Inflate {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node sent no full report within {GAP_BEATS} beats of a gap ({why})"))]
    NoFullReport {
        why: Gap,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} belongs to another node or incarnation"))]
    Fenced {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::NoVersion { .. }
            | Error::Malformed { .. }
            | Error::Decode { .. }
            | Error::Inflate { .. }
            | Error::NoFullReport { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::OtherMajor { .. } => StatusCode::Internal(InternalCode::WireMismatch),
            Error::Identity { source, .. } => source.status_code(),
            Error::Scheduling { source, .. } => source.status_code(),
            Error::Fenced { .. } => StatusCode::Internal(InternalCode::StaleInstance),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the fact wire's checks.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn malformed<T>(what: &'static str, reason: &'static str) -> Result<T> {
    MalformedSnafu { what, reason }.fail()
}
