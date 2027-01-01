//! The error of a connection to a guest agent.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use snafu::{Location, Snafu};

/// Why a handshake, a request or a stream failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("{what} took longer than its bound"))]
    TimedOut {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the connection to the agent failed"))]
    Io {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a frame breaks the wire"))]
    Wire {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent sent {what} where the wire wants another frame"))]
    Unexpected {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent speaks another wire major"))]
    WireMismatch {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the request needs a newer wire than the agent's"))]
    WireTooOld {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent refused: {}: {}", refusal.code, refusal.message))]
    Refused {
        refusal: AgentError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent's Ready does not name the restore seed {machine_id}"))]
    SeedNotTaken {
        machine_id: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the request's deadline passed; it may have taken effect: send it again under its key {key}"
    ))]
    Deadline {
        key: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the connection to the agent ended: {reason}"))]
    Closed {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the process reads no more input, after {sent} bytes were sent to it"))]
    InputEnded {
        sent: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent did not take the process's input: {reason}"))]
    InputRefused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent's streamed answer passed {limit} bytes"))]
    AnswerTooLarge {
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// What the agent refused with, where it did.
    pub fn refusal(&self) -> Option<&AgentError> {
        match self {
            Error::Refused { refusal, .. } => Some(refusal),
            _ => None,
        }
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(match self {
            Error::WireMismatch { .. } => InternalCode::WireMismatch,
            Error::WireTooOld { .. } => InternalCode::Unsupported,
            Error::Deadline { .. } => InternalCode::RequestDeadlineExceeded,
            Error::Refused { refusal, .. } => refusal_code(refusal),
            Error::InputEnded { .. } | Error::InputRefused { .. } => InternalCode::Conflict,
            Error::SeedNotTaken { .. }
            | Error::TimedOut { .. }
            | Error::Closed { .. }
            | Error::Io { .. } => InternalCode::GuestNotReady,
            Error::Wire { .. } | Error::Unexpected { .. } | Error::AnswerTooLarge { .. } => {
                InternalCode::VmmFailed
            }
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The internal code of an agent's refusal.
fn refusal_code(refusal: &AgentError) -> InternalCode {
    match refusal.code {
        AgentErrorCode::InvalidRequest => InternalCode::InvalidRequest,
        AgentErrorCode::NotFound | AgentErrorCode::PermissionDenied | AgentErrorCode::Internal => {
            InternalCode::VmmFailed
        }
        AgentErrorCode::Conflict => InternalCode::Conflict,
        AgentErrorCode::ResourceExhausted => InternalCode::CapacityUnavailable,
        AgentErrorCode::Unsupported => InternalCode::Unsupported,
        AgentErrorCode::Indeterminate => InternalCode::Ambiguous,
    }
}
