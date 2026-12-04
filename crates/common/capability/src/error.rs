//! The errors of capability decisions.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

use crate::capability::{HostCapability, Process};

/// An error of a capability decision: a host refused, or a decision asked twice or of the wrong
/// process.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the host lacks {capability}, which the {process} process requires: {found}"))]
    Refused {
        capability: HostCapability,
        process: Process,
        found: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{setting} is on, but the host lacks {capability} for the {process} process: {found}"
    ))]
    RefusedOn {
        capability: HostCapability,
        process: Process,
        setting: &'static str,
        found: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {process} process does not use {capability}"))]
    NotUsedBy {
        capability: HostCapability,
        process: Process,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {process} process already decided {capability}"))]
    AlreadyDecided {
        capability: HostCapability,
        process: Process,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a capability setting is auto, on or off, not {value:?}"))]
    InvalidSetting {
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write the doctor's report"))]
    Report {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// The capability a refusal names, if this is one.
    pub fn refused_capability(&self) -> Option<HostCapability> {
        match self {
            Error::Refused { capability, .. } | Error::RefusedOn { capability, .. } => {
                Some(*capability)
            }
            Error::NotUsedBy { .. }
            | Error::AlreadyDecided { .. }
            | Error::InvalidSetting { .. }
            | Error::Report { .. } => None,
        }
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::InvalidSetting { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::Refused { .. }
            | Error::RefusedOn { .. }
            | Error::NotUsedBy { .. }
            | Error::AlreadyDecided { .. }
            | Error::Report { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
