//! The agent link's error.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_guest_wire::{AgentError, ForwardRefusal};
use snafu::{Location, Snafu};

/// Why a dial, a handshake, a request or a relay failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot connect to the VMM's vsock socket {}", path.display()))]
    ConnectSocket {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot connect to guest CID {cid} port {port}"))]
    ConnectVsock {
        cid: u32,
        port: u32,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the VMM did not open guest port {port}: {reason}"))]
    VmmRefused {
        port: u32,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("vsock sockets are Linux only"))]
    Unsupported {
        #[snafu(implicit)]
        location: Location,
    },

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

    #[snafu(display("the agent sent a frame the wire refuses"))]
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
        "the agent's Ready does not show the guest its specification lays out: {reason}"
    ))]
    NotAsSpecified {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the request's deadline passed; it may have taken effect: retry with the same key"
    ))]
    Deadline {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the session with the agent ended: {reason}"))]
    Closed {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent did not answer in time, and last: {last}"))]
    Inconclusive {
        last: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the guest's service was not bound after {sends} requests: {last}"))]
    NotBound {
        sends: u32,
        last: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent's streamed answer passed {limit} bytes"))]
    AnswerTooLarge {
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent refused the forward: {refusal}"))]
    ForwardRefused {
        refusal: ForwardRefusal,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// Whether the guest answered and its answer disqualifies it, as opposed to a guest that has
    /// not answered yet, which a readiness wait keeps trying. A refusal that the guest marks
    /// retryable says "not yet".
    pub fn disqualifies(&self) -> bool {
        match self {
            Error::Refused { refusal, .. } => !refusal.retryable,
            Error::Wire { .. }
            | Error::Unexpected { .. }
            | Error::WireMismatch { .. }
            | Error::SeedNotTaken { .. }
            | Error::NotAsSpecified { .. } => true,
            _ => false,
        }
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::WireMismatch { .. } => StatusCode::Internal(InternalCode::WireMismatch),
            Error::WireTooOld { .. } | Error::Unsupported { .. } => {
                StatusCode::Internal(InternalCode::Unsupported)
            }
            Error::Deadline { .. } => StatusCode::Internal(InternalCode::RequestDeadlineExceeded),
            Error::Refused { refusal, .. } => StatusCode::Internal(refusal_code(refusal)),
            Error::ForwardRefused { .. } | Error::NotAsSpecified { .. } => {
                StatusCode::Internal(InternalCode::GuestNotReady)
            }
            Error::SeedNotTaken { .. }
            | Error::Inconclusive { .. }
            | Error::NotBound { .. }
            | Error::VmmRefused { .. }
            | Error::ConnectSocket { .. }
            | Error::ConnectVsock { .. }
            | Error::TimedOut { .. }
            | Error::Closed { .. }
            | Error::Io { .. } => StatusCode::Internal(InternalCode::GuestNotReady),
            Error::Wire { .. } | Error::Unexpected { .. } | Error::AnswerTooLarge { .. } => {
                StatusCode::Internal(InternalCode::VmmFailed)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The internal code of an agent's refusal.
fn refusal_code(refusal: &AgentError) -> InternalCode {
    use agentrun_guest_wire::AgentErrorCode as C;
    match refusal.code {
        C::InvalidRequest => InternalCode::InvalidRequest,
        C::NotFound | C::PermissionDenied | C::Internal => InternalCode::VmmFailed,
        C::Conflict => InternalCode::Conflict,
        C::ResourceExhausted => InternalCode::CapacityUnavailable,
        C::Unsupported => InternalCode::Unsupported,
        C::Indeterminate => InternalCode::Ambiguous,
    }
}
