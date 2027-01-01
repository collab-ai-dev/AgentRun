//! The network process's error: what stops a listener, a channel connection, a key load or an
//! upgrade. A request's refusal is never one: it is a [`crate::Refusal`], answered to the caller.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the network process cannot serve something.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum IngressError {
    #[snafu(display("cannot bind the {what} at {listen}"))]
    Bind {
        what: &'static str,
        listen: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot serve the data listener"))]
    Listen {
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} on the network channel"))]
    ChannelIo {
        what: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel refused a frame"))]
    ChannelFrame {
        source: agentrun_node_channel::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel's peer runs as uid {uid}, not {expected}"))]
    PeerRefused {
        uid: u32,
        expected: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel's peer sent a change this process does not know"))]
    UnknownChange {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel refused its peer: {reason}"))]
    ChannelRefused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read the key file {}", path.display()))]
    KeyFile {
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket keys do not load"))]
    TicketKeys {
        #[snafu(source)]
        error: agentrun_ticket::KeyError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the listener's TLS identity does not load"))]
    Identity {
        #[snafu(source)]
        error: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the hot upgrade failed at {step}"))]
    Upgrade {
        step: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the hot upgrade is refused: {reason}"))]
    UpgradeRefused {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the {what} is not at {listen}, where this process is configured: restart the unit to move it"
    ))]
    ListenerMoved {
        what: &'static str,
        listen: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the hot upgrade's peer broke the handoff: {reason}"))]
    Handoff {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the service manager's descriptors are malformed: {reason}"))]
    InheritedDescriptors {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this platform cannot {what}"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for IngressError {
    fn status_code(&self) -> StatusCode {
        match self {
            IngressError::PeerRefused { .. } => StatusCode::Public(PublicCode::Forbidden.answer()),
            IngressError::ChannelFrame { source, .. } => source.status_code(),
            IngressError::Listen { source, .. } => source.status_code(),
            IngressError::UnknownChange { .. } | IngressError::ChannelRefused { .. } => {
                StatusCode::Internal(InternalCode::WireMismatch)
            }
            IngressError::Unsupported { .. } => {
                StatusCode::Public(PublicCode::UnsupportedCombination.answer())
            }
            IngressError::UpgradeRefused { .. } | IngressError::ListenerMoved { .. } => {
                StatusCode::Public(PublicCode::LifecycleConflict.answer())
            }
            IngressError::Bind { .. }
            | IngressError::ChannelIo { .. }
            | IngressError::KeyFile { .. }
            | IngressError::TicketKeys { .. }
            | IngressError::Identity { .. }
            | IngressError::Upgrade { .. }
            | IngressError::Handoff { .. }
            | IngressError::InheritedDescriptors { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = IngressError> = std::result::Result<T, E>;
