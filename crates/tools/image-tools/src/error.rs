//! The errors of the image tools.

use std::any::Any;
use std::path::PathBuf;

use agentrun_artifact_format::FormatError;
use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_image_builder::BuildError;
use agentrun_origin::OriginError;
use snafu::{Location, Snafu};

/// An error of the image tools.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ToolError {
    #[snafu(display("{what}: {detail}"))]
    Invalid {
        what: &'static str,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the OCI layout refuses the image: {detail}"))]
    Layout {
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} has {actual}, not {expected}"))]
    Mismatch {
        what: String,
        expected: String,
        actual: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {action} `{}`", path.display()))]
    Io {
        action: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot parse {what}"))]
    Json {
        what: String,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the registry answered {status} to {what}"))]
    Status {
        what: String,
        status: u16,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot reach the registry for {what}: {detail}"))]
    Transport {
        what: String,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the registry did not answer {what} in time"))]
    Timeout {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the build failed"))]
    Build {
        source: BuildError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin refused an upload"))]
    Origin {
        source: OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a document is refused"))]
    Format {
        source: FormatError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for ToolError {
    fn status_code(&self) -> StatusCode {
        match self {
            ToolError::Invalid { .. } | ToolError::Layout { .. } | ToolError::Json { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            ToolError::Mismatch { .. } => StatusCode::Internal(InternalCode::ArtifactUnavailable),
            ToolError::Io { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            ToolError::Status { status, .. } if *status == 429 || *status >= 500 => {
                StatusCode::Internal(InternalCode::RemoteUnavailable)
            }
            ToolError::Status { .. } => StatusCode::Public(PublicCode::NotFound.answer()),
            ToolError::Transport { .. } | ToolError::Timeout { .. } => {
                StatusCode::Internal(InternalCode::RemoteUnavailable)
            }
            ToolError::Build { source, .. } => source.status_code(),
            ToolError::Origin { source, .. } => source.status_code(),
            ToolError::Format { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the image tools.
pub type Result<T, E = ToolError> = std::result::Result<T, E>;

/// Refuses an input.
pub(crate) fn invalid<T>(what: &'static str, detail: impl Into<String>) -> Result<T> {
    InvalidSnafu {
        what,
        detail: detail.into(),
    }
    .fail()
}

/// Refuses an OCI layout's content.
pub(crate) fn bad_layout<T>(detail: impl Into<String>) -> Result<T> {
    LayoutSnafu {
        detail: detail.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
