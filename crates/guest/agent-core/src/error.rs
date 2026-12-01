//! The agent core's error, and the refusals it answers on the wire.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use snafu::{Location, Snafu};

/// Why a frame, a connection or a step of the core failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the frame's payload is not an envelope"))]
    Envelope {
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the envelope carries nothing"))]
    NoPayload {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the control frame does not match its schema"))]
    Frame {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a value does not convert to JSON"))]
    Json {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the wire refused a frame"))]
    Wire {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the connection's transport failed"))]
    Transport {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer stopped reading its control frames"))]
    ControlLaneFull {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Wire { source, .. } => source.status_code(),
            Error::Transport { .. } | Error::ControlLaneFull { .. } => {
                StatusCode::Internal(InternalCode::GuestNotReady)
            }
            _ => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A refusal the agent answers: `code`, a message, and whether the same request may succeed
/// later.
pub fn refusal(code: AgentErrorCode, message: impl Into<String>) -> AgentError {
    AgentError {
        code,
        message: message.into(),
        retryable: matches!(code, AgentErrorCode::ResourceExhausted),
    }
}

/// `invalid_request`.
pub fn invalid(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::InvalidRequest, message)
}

/// `not_found`.
pub fn not_found(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::NotFound, message)
}

/// `conflict`.
pub fn conflict(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Conflict, message)
}

/// `resource_exhausted`, retryable.
pub fn exhausted(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::ResourceExhausted, message)
}

/// `unsupported`.
pub fn unsupported(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Unsupported, message)
}

/// `internal`.
pub fn internal(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Internal, message)
}

/// `indeterminate`.
pub fn indeterminate(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Indeterminate, message)
}
