//! The simulator's errors: a run that cannot be set up, or a production state machine that
//! refused what the simulator handed it. An invariant a run breaks is no error: it is a
//! [`Violation`](crate::invariants::Violation) in the run's report.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// An error of the simulator.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SimError {
    /// A run's configuration is outside its bounds.
    #[snafu(display("invalid simulation setting: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The in-process runtime the admin worker's calls are polled in did not start.
    #[snafu(display("the simulation runtime did not start"))]
    Runtime {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The control store refused a setup write.
    #[snafu(display("the control store refused {what}"))]
    Store {
        what: &'static str,
        source: agentrun_cp_store::StoreError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The derived state refused a setup.
    #[snafu(display("the derived state refused {what}"))]
    Derived {
        what: &'static str,
        source: agentrun_cp_derived::DerivedError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The Redis of the run refused a setup.
    #[snafu(display("the Redis of the run refused {what}"))]
    Redis {
        what: &'static str,
        #[snafu(source)]
        error: redis::RedisError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The placement engine refused a setup.
    #[snafu(display("the placement engine refused {what}"))]
    Placement {
        what: &'static str,
        source: agentrun_cp_placement::PlacementError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A scheduling value was refused.
    #[snafu(display("a scheduling value was refused: {what}"))]
    Scheduling {
        what: &'static str,
        source: agentrun_scheduling::SchedulingError,
        #[snafu(implicit)]
        location: Location,
    },

    /// An identity was refused.
    #[snafu(display("an identity was refused: {what}"))]
    Identity {
        what: &'static str,
        source: agentrun_identity::IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A domain value was refused.
    #[snafu(display("a domain value was refused: {what}"))]
    Domain {
        what: &'static str,
        source: agentrun_domain::DomainError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A fact the simulator built was refused.
    #[snafu(display("a fact was refused: {what}"))]
    Facts {
        what: &'static str,
        source: agentrun_fact_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A placement message the simulator built was refused.
    #[snafu(display("a placement message was refused: {what}"))]
    Wire {
        what: &'static str,
        source: agentrun_placement_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The admin worker refused its setup.
    #[snafu(display("the admin worker refused {what}"))]
    Admin {
        what: &'static str,
        source: agentrun_cp_admin::AdminError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A model the simulator built does not encode.
    #[snafu(display("a {what} does not encode"))]
    Encode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The simulator's result.
pub type Result<T, E = SimError> = std::result::Result<T, E>;

impl ErrorExt for SimError {
    fn status_code(&self) -> StatusCode {
        match self {
            SimError::Config { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            SimError::Runtime { .. } | SimError::Redis { .. } | SimError::Encode { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            SimError::Store { source, .. } => source.status_code(),
            SimError::Derived { source, .. } => source.status_code(),
            SimError::Placement { source, .. } => source.status_code(),
            SimError::Scheduling { source, .. } => source.status_code(),
            SimError::Identity { source, .. } => source.status_code(),
            SimError::Domain { source, .. } => source.status_code(),
            SimError::Facts { source, .. } => source.status_code(),
            SimError::Wire { source, .. } => source.status_code(),
            SimError::Admin { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A configuration refusal.
pub(crate) fn config<T>(reason: impl Into<String>) -> Result<T> {
    ConfigSnafu {
        reason: reason.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
