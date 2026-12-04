//! The errors of this crate: settings and host facts that cannot be sold, and calls that break
//! the ledgers' bookkeeping. A refusal of an admission is not an error: it is a
//! [`Refusal`](crate::Refusal), a reply.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum LaunchError {
    #[snafu(display("invalid {what}: {reason}"))]
    InvalidSetting {
        what: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the host sells no {resource}: its reserves take all of it"))]
    HostTooSmall {
        resource: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a memory overcommit above 1 needs the balloon's free page reporting"))]
    OvercommitWithoutReporting {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} overflows"))]
    Overflow {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} is charged twice"))]
    DuplicateRow {
        sandbox: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no admission {admission} is in flight"))]
    UnknownAdmission {
        admission: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} has no charge on the ledger"))]
    UnknownRow {
        sandbox: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a step of sandbox {sandbox} that charges more must be admitted"))]
    UnadmittedIncrease {
        sandbox: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the requested disk of {requested_mib} MiB is below the template's {template_mib} MiB"
    ))]
    DiskBelowTemplate {
        requested_mib: u64,
        template_mib: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for LaunchError {
    fn status_code(&self) -> StatusCode {
        match self {
            LaunchError::DiskBelowTemplate { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            // A step or commit the ledger does not know lost a race with another writer of the
            // same row: a conflict, never a retry of the same call.
            LaunchError::UnknownAdmission { .. }
            | LaunchError::UnknownRow { .. }
            | LaunchError::DuplicateRow { .. }
            | LaunchError::UnadmittedIncrease { .. } => {
                StatusCode::Internal(InternalCode::Conflict)
            }
            // Settings and host facts that cannot be sold refuse the node's start.
            LaunchError::InvalidSetting { .. }
            | LaunchError::HostTooSmall { .. }
            | LaunchError::OvercommitWithoutReporting { .. }
            | LaunchError::Overflow { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = LaunchError> = std::result::Result<T, E>;

pub(crate) fn invalid<T>(what: &'static str, reason: &'static str) -> Result<T> {
    InvalidSettingSnafu { what, reason }.fail()
}
