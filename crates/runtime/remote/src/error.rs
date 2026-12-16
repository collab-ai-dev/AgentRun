//! The remote process's error, and how each one is answered on the remote channel.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A result of the remote process.
pub type Result<T, E = RemoteError> = std::result::Result<T, E>;

/// Why the remote process could not do what it was asked.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum RemoteError {
    #[snafu(display("refused: {reason}"))]
    Refused {
        reason: String,
        /// Whether another node, or this one later, could answer differently.
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("another open founds device {key} now"))]
    FoundingElsewhere {
        key: String,
        /// The founding's end, which the open waits on before it opens again.
        wait: crate::driver::shared::FoundingWait,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not supported here"))]
    Unsupported {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {}", path.display()))]
    Io {
        what: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the channel's socket failed to {what}"))]
    Socket {
        what: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a record of {what} is not valid JSON"))]
    Json {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a frame of the remote channel is refused"))]
    Frame {
        source: agentrun_node_channel::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a message of {what} does not decode"))]
    Decode {
        what: &'static str,
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the remote channel's peer broke its rules: {reason}"))]
    Protocol {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("peer uid {uid} is not the control account {expected}"))]
    PeerRefused {
        uid: u32,
        expected: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the start is refused: {reason}"))]
    Start {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a publication step failed"))]
    Publication {
        source: agentrun_publication::PublicationError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a remote read failed"))]
    Read {
        source: agentrun_remote_reads::ReadError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the durable origin failed"))]
    Origin {
        source: agentrun_origin::OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a device failed"))]
    Device {
        source: agentrun_ublk::UblkError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a memory chain could not be read"))]
    Pager {
        source: agentrun_pager::PagerError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a document is refused"))]
    Format {
        source: agentrun_artifact_format::FormatError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a layer could not be read"))]
    Layer {
        source: agentrun_layer_codec::LayerError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer transport's TLS failed"))]
    Tls {
        #[snafu(source)]
        error: rustls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a peer exchange failed: {reason}"))]
    Peer {
        reason: String,
        /// Whether asking again could be answered.
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a backing failed"))]
    Backing {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a task of the process ended without its answer"))]
    Task {
        #[snafu(source)]
        error: tokio::task::JoinError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl RemoteError {
    /// A refusal of `reason`.
    pub fn refused(reason: impl Into<String>, retryable: bool) -> Self {
        RefusedSnafu {
            reason: reason.into(),
            retryable,
        }
        .build()
    }

    /// How the remote channel answers this error: its reason, and whether asking again could be
    /// answered differently.
    pub fn refusal(&self) -> (String, bool) {
        let retryable = match self {
            RemoteError::Refused { retryable, .. } | RemoteError::Peer { retryable, .. } => {
                *retryable
            }
            RemoteError::FoundingElsewhere { .. } => true,
            RemoteError::Unsupported { .. }
            | RemoteError::Json { .. }
            | RemoteError::Frame { .. }
            | RemoteError::Decode { .. }
            | RemoteError::Protocol { .. }
            | RemoteError::PeerRefused { .. }
            | RemoteError::Format { .. } => false,
            RemoteError::Publication { source, .. } => {
                source.class() == agentrun_publication::FailureClass::Retryable
            }
            RemoteError::Read { source, .. } => source.is_retryable(),
            RemoteError::Origin { source, .. } => source.is_retryable(),
            _ => true,
        };
        (chain_text(self), retryable)
    }
}

/// The error and its causes on one line.
pub(crate) fn chain_text(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        let part = next.to_string();
        if !text.ends_with(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        cause = next.source();
    }
    text
}

impl ErrorExt for RemoteError {
    fn status_code(&self) -> StatusCode {
        match self {
            RemoteError::Refused { retryable, .. } | RemoteError::Peer { retryable, .. } => {
                if *retryable {
                    StatusCode::Internal(InternalCode::RemoteUnavailable)
                } else {
                    StatusCode::Internal(InternalCode::InvalidRequest)
                }
            }
            RemoteError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            RemoteError::Json { .. }
            | RemoteError::Frame { .. }
            | RemoteError::Decode { .. }
            | RemoteError::Protocol { .. }
            | RemoteError::PeerRefused { .. } => StatusCode::Internal(InternalCode::WireMismatch),
            RemoteError::Start { .. } | RemoteError::FoundingElsewhere { .. } => {
                StatusCode::Internal(InternalCode::RemoteUnavailable)
            }
            RemoteError::Io { .. }
            | RemoteError::Socket { .. }
            | RemoteError::Tls { .. }
            | RemoteError::Task { .. } => StatusCode::Internal(InternalCode::RemoteUnavailable),
            RemoteError::Publication { source, .. } => source.status_code(),
            RemoteError::Read { source, .. } => source.status_code(),
            RemoteError::Origin { source, .. } => source.status_code(),
            RemoteError::Device { source, .. } => source.status_code(),
            RemoteError::Pager { source, .. } => source.status_code(),
            RemoteError::Format { source, .. } => source.status_code(),
            RemoteError::Layer { source, .. } => source.status_code(),
            RemoteError::Backing { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
