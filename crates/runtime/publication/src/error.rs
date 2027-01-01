//! The errors of a publication, and the class of failure each one is.

use std::any::Any;
use std::fmt;
use std::io;
use std::path::PathBuf;

use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_layer_codec::LayerError;
use agentrun_origin::{Fault, OpenUpload};
use serde::{Deserialize, Serialize};
use snafu::{Location, Snafu};

/// What a failed step means for its job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureClass {
    /// The same step may succeed later: the job tries again after its jittered wait.
    Retryable,
    /// No wait mends it: the job waits for an operator, who is asked again from time to time.
    Blocked,
    /// No wait and no operator mends it: the job ends `failed` and releases what it uploaded.
    Terminal,
}

impl FailureClass {
    /// The class's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            FailureClass::Retryable => "retryable",
            FailureClass::Blocked => "blocked",
            FailureClass::Terminal => "terminal",
        }
    }
}

impl fmt::Display for FailureClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A failed or refused publication step.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PublicationError {
    #[snafu(display("cannot {op} {}", path.display()))]
    Io {
        op: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the store's objects are being reclaimed: the encode waits"))]
    Reclaiming {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the closure is not the one its seal saw: {reason}"))]
    ClosureChanged {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node no longer holds {what}"))]
    Gone {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node no longer holds the sealed artifact {artifact}"))]
    ArtifactGone {
        artifact: agentrun_identity::ArtifactId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "neither the origin nor this node holds {} layers that the closure references, {} among them",
        names.len(),
        names.first().map(ToString::to_string).unwrap_or_default()
    ))]
    Unreferenced {
        names: Vec<agentrun_artifact_format::ObjectName>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the cell did not say which copies it holds of {names} referenced layers"))]
    Unanswered {
        names: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the order is refused: {reason}"))]
    Refused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the publication does not fit: {reason}"))]
    TooLarge {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} breaks its portable format"))]
    Format {
        what: &'static str,
        source: agentrun_artifact_format::FormatError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the layer codec failed on {what}"))]
    Layer {
        what: &'static str,
        source: LayerError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the disk chain's deltas cannot be read"))]
    Chain {
        source: agentrun_chains::ChainError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the delta {} cannot be read", path.display()))]
    Delta {
        path: PathBuf,
        source: agentrun_cow::EngineError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot copy {} by its data extents", path.display()))]
    Copy {
        path: PathBuf,
        source: agentrun_block_sys::BlockError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot find the data extents of {}", path.display()))]
    Extents {
        path: PathBuf,
        source: agentrun_block_sys::BlockError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} does not read back as what was encoded"))]
    Verify {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} appeared at another size while this node linked it", path.display()))]
    Torn {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the step's record cannot be encoded"))]
    Encode {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin failed to store {what}"))]
    Origin {
        what: String,
        source: agentrun_origin::OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the encode failed: {source}"))]
    Encoder {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a store of the pending encode failed: {source}"))]
    EncodeStore {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the step was stopped"))]
    Stopped {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("fence {fence} is below the job's fence {current}"))]
    Fenced {
        fence: u64,
        current: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a task of the publication ended"))]
    Task {
        #[snafu(source)]
        error: tokio::task::JoinError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl PublicationError {
    /// A reclaim of the store runs that did not end while an encode waited for it.
    pub fn reclaiming() -> PublicationError {
        ReclaimingSnafu.build()
    }

    /// What this failure means for the job.
    pub fn class(&self) -> FailureClass {
        match self {
            PublicationError::ClosureChanged { .. }
            | PublicationError::ArtifactGone { .. }
            | PublicationError::Gone { .. }
            | PublicationError::TooLarge { .. } => FailureClass::Terminal,
            PublicationError::Refused { .. }
            | PublicationError::Unreferenced { .. }
            | PublicationError::Format { .. }
            | PublicationError::Verify { .. }
            | PublicationError::Encode { .. } => FailureClass::Blocked,
            // An encoder writes through its own buffers: a disk that fills shows as its error,
            // and means what the same write means outside of it.
            PublicationError::Layer { source, .. } => match source {
                LayerError::Sink { error, .. } | LayerError::Threads { error, .. } => {
                    class_of_io(error.kind())
                }
                LayerError::Source { .. } => FailureClass::Retryable,
                _ => FailureClass::Blocked,
            },
            PublicationError::Origin { source, .. } => match source.fault() {
                Fault::NotNow | Fault::NotReady | Fault::CredentialRefused => {
                    FailureClass::Retryable
                }
                Fault::NotHere | Fault::Permanent => FailureClass::Blocked,
            },
            PublicationError::Encoder { source, .. }
            | PublicationError::EncodeStore { source, .. } => {
                if source.is_retryable() {
                    FailureClass::Retryable
                } else {
                    FailureClass::Blocked
                }
            }
            PublicationError::Chain { source, .. } => match source.raw_os_error() {
                Some(code) => class_of_io(io::Error::from_raw_os_error(code).kind()),
                None => FailureClass::Blocked,
            },
            PublicationError::Io { error, .. } => class_of_io(error.kind()),
            PublicationError::Reclaiming { .. }
            | PublicationError::Unanswered { .. }
            | PublicationError::Delta { .. }
            | PublicationError::Copy { .. }
            | PublicationError::Extents { .. }
            | PublicationError::Torn { .. }
            | PublicationError::Stopped { .. }
            | PublicationError::Fenced { .. }
            | PublicationError::Task { .. } => FailureClass::Retryable,
        }
    }

    /// The upload a stopped multipart put leaves to resume, if any.
    pub fn resumable_upload(&self) -> Option<&OpenUpload> {
        match self {
            PublicationError::Origin { source, .. } => source.resumable_upload(),
            _ => None,
        }
    }
}

/// What a failure of the node's own files means for a job: a full disk, a read that failed or no
/// free descriptor passes, and what this process may not write waits for an operator.
fn class_of_io(kind: io::ErrorKind) -> FailureClass {
    match kind {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            FailureClass::Blocked
        }
        _ => FailureClass::Retryable,
    }
}

impl ErrorExt for PublicationError {
    fn status_code(&self) -> StatusCode {
        match self {
            PublicationError::Origin { source, .. } => source.status_code(),
            PublicationError::Encoder { source, .. }
            | PublicationError::EncodeStore { source, .. } => source.status_code(),
            PublicationError::Chain { source, .. } => source.status_code(),
            PublicationError::Fenced { .. } => StatusCode::Internal(InternalCode::Conflict),
            _ => match self.class() {
                FailureClass::Terminal => {
                    StatusCode::Public(PublicCode::PublicationFailed.answer())
                }
                FailureClass::Blocked => StatusCode::Internal(InternalCode::BackingFailed),
                FailureClass::Retryable => StatusCode::Internal(InternalCode::ArtifactUnavailable),
            },
        }
    }

    fn is_retryable(&self) -> bool {
        self.class() == FailureClass::Retryable
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The error of a read of a local file through the layer codec's byte source.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SourceError {
    #[snafu(display("cannot read {length} bytes at {offset} of a {size}-byte file"))]
    Read {
        offset: u64,
        length: u64,
        size: u64,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for SourceError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::BackingFailed)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of a publication step.
pub type Result<T, E = PublicationError> = std::result::Result<T, E>;

/// Refuses an order.
pub(crate) fn refused<T>(reason: impl Into<String>) -> Result<T> {
    RefusedSnafu {
        reason: reason.into(),
    }
    .fail()
}

/// Ends the step: the closure changed since its seal.
pub(crate) fn changed<T>(reason: impl Into<String>) -> Result<T> {
    ClosureChangedSnafu {
        reason: reason.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
