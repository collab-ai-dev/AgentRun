//! The agent link's error.

use std::any::Any;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_guest_client::Error as SessionError;
use agentrun_guest_wire::{AgentError, ForwardRefusal};
use snafu::{Location, Snafu};

use crate::link::Unready;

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

    /// A session's own failure.
    #[snafu(transparent)]
    Session {
        source: SessionError,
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

    #[snafu(display("the agent closed the connection: {reason}"))]
    Closed {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the agent did not answer in {:.1} s: {attempts} connections, {accepted} accepted; last: \
         {last}",
        waited.as_secs_f64()
    ))]
    Inconclusive {
        waited: Duration,
        /// The connections tried.
        attempts: u32,
        /// Those that the guest took.
        accepted: u32,
        /// What the last one failed with.
        last: String,
        cause: Unready,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the agent broke the wire on two connections in a row; last: {last}"))]
    BrokenWire {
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

    #[snafu(display("the agent refused the forward: {refusal}"))]
    ForwardRefused {
        refusal: ForwardRefusal,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// What the agent refused with, where it did.
    pub fn refusal(&self) -> Option<&AgentError> {
        match self {
            Error::Session { source, .. } => source.refusal(),
            _ => None,
        }
    }

    /// Whether the guest answered and its answer disqualifies it, as opposed to a guest that has
    /// not answered yet, which a readiness wait keeps trying. A refusal that the guest marks
    /// retryable says "not yet". So does one frame that breaks the wire: a connection that a
    /// restore cut may end in the middle of one.
    pub fn disqualifies(&self) -> bool {
        match self {
            Error::Session { source, .. } => match source {
                SessionError::Refused { refusal, .. } => !refusal.retryable,
                SessionError::WireMismatch { .. } | SessionError::SeedNotTaken { .. } => true,
                _ => false,
            },
            Error::NotAsSpecified { .. } | Error::BrokenWire { .. } => true,
            _ => false,
        }
    }

    /// Whether the guest sent something that the wire refuses.
    pub(crate) fn breaks_the_wire(&self) -> bool {
        matches!(
            self,
            Error::Session {
                source: SessionError::Wire { .. } | SessionError::Unexpected { .. },
                ..
            }
        )
    }

    /// Why a guest is not ready, by this failure of a connection to it.
    pub fn unready(&self) -> Unready {
        match self {
            Error::ConnectSocket { error, .. } if error.kind() == ErrorKind::NotFound => {
                Unready::NoSocket
            }
            Error::Inconclusive { cause, .. } => *cause,
            Error::NotAsSpecified { .. } => Unready::Refused,
            Error::BrokenWire { .. } | Error::Wire { .. } => Unready::Wire,
            Error::TimedOut { .. } => Unready::Silent,
            Error::Session { source, .. } => match source {
                SessionError::TimedOut { .. } | SessionError::Deadline { .. } => Unready::Silent,
                SessionError::Refused { .. } | SessionError::SeedNotTaken { .. } => {
                    Unready::Refused
                }
                SessionError::Closed { .. } | SessionError::Io { .. } => Unready::Closed,
                _ => Unready::Wire,
            },
            Error::Io { .. } | Error::Closed { .. } | Error::NotBound { .. } => Unready::Closed,
            Error::ConnectSocket { .. }
            | Error::ConnectVsock { .. }
            | Error::VmmRefused { .. }
            | Error::ForwardRefused { .. }
            | Error::Unsupported { .. } => Unready::VmmRefused,
        }
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            Error::Session { source, .. } => source.status_code(),
            Error::Wire { .. } | Error::BrokenWire { .. } => {
                StatusCode::Internal(InternalCode::VmmFailed)
            }
            Error::ForwardRefused { .. }
            | Error::NotAsSpecified { .. }
            | Error::Inconclusive { .. }
            | Error::NotBound { .. }
            | Error::VmmRefused { .. }
            | Error::ConnectSocket { .. }
            | Error::ConnectVsock { .. }
            | Error::TimedOut { .. }
            | Error::Closed { .. }
            | Error::Io { .. } => StatusCode::Internal(InternalCode::GuestNotReady),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
