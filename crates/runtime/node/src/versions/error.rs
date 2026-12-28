//! What a store of disk versions refuses, and what fails under it.

use agentrun_chains::ChainError;
use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::DiskVersionId;
use snafu::{Location, Snafu};

/// What holds the space of a store that is over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverWhy {
    /// Versions the tenant marked to keep.
    Kept,
    /// Versions on their way to the origin.
    Uploading,
}

/// An error of a store of disk versions.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum VersionError {
    #[snafu(display("the version store failed to {what}"))]
    Chain {
        what: &'static str,
        source: ChainError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{file} of the version store cannot be read: {reason}"))]
    Record {
        file: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the disk version {id} exists already"))]
    Known {
        id: DiskVersionId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the cut {name} was recorded already: a name was used twice"))]
    HeadKnown {
        name: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the disk version {id} is not found"))]
    NotFound {
        id: DiskVersionId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid disk version: {what}"))]
    Invalid {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{}", over_text(*why, *bytes, *max_bytes)))]
    Over {
        why: OverWhy,
        bytes: u64,
        max_bytes: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The refusal of a take, with both numbers and the way out.
fn over_text(why: OverWhy, bytes: u64, max_bytes: u64) -> String {
    match why {
        OverWhy::Kept => format!(
            "the versions it keeps take {bytes} bytes, more than their max_bytes of {max_bytes}: delete one, or keep one less"
        ),
        OverWhy::Uploading => format!(
            "{bytes} bytes wait for the origin, more than the max_bytes of {max_bytes}: wait, or delete one"
        ),
    }
}

/// The result of a store of disk versions.
pub type Result<T, E = VersionError> = std::result::Result<T, E>;

impl ErrorExt for VersionError {
    fn status_code(&self) -> StatusCode {
        match self {
            VersionError::Chain { source, .. } => source.status_code(),
            VersionError::Record { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            VersionError::Known { .. }
            | VersionError::HeadKnown { .. }
            | VersionError::NotFound { .. }
            | VersionError::Over { .. } => StatusCode::Internal(InternalCode::Conflict),
            VersionError::Invalid { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
