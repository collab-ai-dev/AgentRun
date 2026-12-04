//! The mount server's error.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the mount server, or the node's client of it, cannot do something.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum MountServerError {
    #[snafu(display("cannot {what} {}", path.display()))]
    File {
        what: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what}"))]
    Io {
        what: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is invalid: {reason}"))]
    Invalid {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} conflicts: {reason}"))]
    Conflict {
        what: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the store refused {what}"))]
    Store {
        what: String,
        source: agentrun_origin::OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the mount server answered: {message}"))]
    Answer {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the mount server is unreachable: {reason}"))]
    Unreachable {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a control message does not parse"))]
    Message {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for MountServerError {
    fn status_code(&self) -> StatusCode {
        match self {
            MountServerError::Invalid { .. } | MountServerError::Message { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            MountServerError::Conflict { .. } => {
                StatusCode::Public(PublicCode::LifecycleConflict.answer())
            }
            MountServerError::Store { source, .. } => source.status_code(),
            MountServerError::Unreachable { .. } => {
                StatusCode::Public(PublicCode::CapacityUnavailable.answer())
            }
            MountServerError::File { .. }
            | MountServerError::Io { .. }
            | MountServerError::Answer { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = MountServerError> = std::result::Result<T, E>;
