//! The errors of this crate.

use std::any::Any;
use std::path::PathBuf;

use agentrun_artifact_format::FormatError;
use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_layer_codec::LayerError;
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum BuildError {
    #[snafu(display("the image is refused: {what}: {detail}"))]
    Refused {
        what: &'static str,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an EROFS image is refused: {detail}"))]
    Erofs {
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an image does not agree with its recipe: {detail}"))]
    Recipe {
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} has digest {actual}, not {expected}"))]
    Digest {
        what: String,
        expected: String,
        actual: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} passes its limit of {limit}"))]
    Limit {
        what: &'static str,
        limit: u64,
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

    #[snafu(display("cannot read a layer's tar stream"))]
    Tar {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("`{program}` failed ({status}): {stderr}"))]
    Command {
        program: String,
        status: String,
        stderr: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not supported on this host"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a builder was given {detail}"))]
    Input {
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an image cannot be read"))]
    Source {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a layer cannot be encoded or read back"))]
    Layer {
        source: LayerError,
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

impl ErrorExt for BuildError {
    fn status_code(&self) -> StatusCode {
        match self {
            BuildError::Refused { .. } | BuildError::Limit { .. } | BuildError::Input { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            // An image that does not read as its format, or bytes that do not hash to their
            // name, is a damaged artifact; a sound copy may read.
            BuildError::Erofs { .. } | BuildError::Digest { .. } => {
                StatusCode::Internal(InternalCode::ArtifactUnavailable)
            }
            BuildError::Recipe { .. } | BuildError::Command { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            BuildError::Io { .. } | BuildError::Tar { .. } => {
                StatusCode::Internal(InternalCode::BackingFailed)
            }
            BuildError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            BuildError::Source { source, .. } => source.status_code(),
            BuildError::Layer { source, .. } => source.status_code(),
            BuildError::Format { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = BuildError> = std::result::Result<T, E>;

/// Refuses the image being built.
pub(crate) fn refuse<T>(what: &'static str, detail: impl Into<String>) -> Result<T> {
    RefusedSnafu {
        what,
        detail: detail.into(),
    }
    .fail()
}

/// Refuses an EROFS image's bytes.
pub(crate) fn bad_erofs<T>(detail: impl Into<String>) -> Result<T> {
    ErofsSnafu {
        detail: detail.into(),
    }
    .fail()
}

/// Refuses a caller's input.
pub(crate) fn bad_input<T>(detail: impl Into<String>) -> Result<T> {
    InputSnafu {
        detail: detail.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
