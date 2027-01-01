//! Why an agent does not keep the list.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_guest_wire::AgentError;
use snafu::{Location, Snafu};

/// What broke within one scenario.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Fault {
    #[snafu(display("cannot connect to the agent"))]
    Connect {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("cannot send a frame to the agent"))]
    Send {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a frame breaks the wire, or the agent ended the connection"))]
    Frame {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the scenario's own request does not fit the wire"))]
    Request {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the agent refused {what}: {}: {}", refused.code, refused.message))]
    Refused {
        what: &'static str,
        refused: Box<AgentError>,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{rule}; the agent answered {saw}"))]
    Broken {
        rule: &'static str,
        saw: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Fault {
    fn status_code(&self) -> StatusCode {
        match self {
            Fault::Frame { source, .. } => source.status_code(),
            Fault::Connect { .. }
            | Fault::Send { .. }
            | Fault::Request { .. }
            | Fault::Refused { .. }
            | Fault::Broken { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The scenario an agent fails.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the agent does not keep the wire scenario {scenario}"))]
    Scenario {
        scenario: &'static str,
        source: Fault,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Scenario { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
