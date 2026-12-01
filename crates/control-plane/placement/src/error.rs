//! The errors of the placement engine.

use std::any::Any;

use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use agentrun_scheduling::SchedulingError;
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PlacementError {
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

    #[snafu(display("the peer's contract version is refused"))]
    Version {
        source: agentrun_fact_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a node's fact is refused"))]
    Facts {
        source: agentrun_fact_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a node's placement message is refused"))]
    Wire {
        source: agentrun_placement_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} belongs to another node or incarnation"))]
    Fenced {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node refused the call: {what}"))]
    Transport {
        what: &'static str,
        #[snafu(source)]
        error: tonic::Status,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot dial node {node}"))]
    Dial {
        node: String,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} timed out"))]
    Timeout {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the placement channel to {node} ended"))]
    ChannelEnded {
        node: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the placement engine stopped"))]
    EngineStopped {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for PlacementError {
    fn status_code(&self) -> StatusCode {
        match self {
            PlacementError::Malformed { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            PlacementError::Identity { source, .. } => source.status_code(),
            PlacementError::Scheduling { source, .. } => source.status_code(),
            PlacementError::Version { source, .. } => source.status_code(),
            PlacementError::Facts { source, .. } => source.status_code(),
            PlacementError::Wire { source, .. } => source.status_code(),
            PlacementError::Fenced { .. } => StatusCode::Internal(InternalCode::StaleInstance),
            PlacementError::Transport { .. }
            | PlacementError::Dial { .. }
            | PlacementError::Timeout { .. }
            | PlacementError::ChannelEnded { .. } => {
                StatusCode::Internal(InternalCode::CapacityUnavailable)
            }
            PlacementError::EngineStopped { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = PlacementError> = std::result::Result<T, E>;

pub(crate) fn malformed<T>(what: &'static str, reason: &'static str) -> Result<T> {
    MalformedSnafu { what, reason }.fail()
}
