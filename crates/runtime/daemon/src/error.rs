//! The binary's error: a command line it cannot read, a file it cannot load, a start it refuses,
//! and a failure of a crate it composes.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{IntoError as _, Location, Snafu};

/// A result of the binary.
pub type Result<T, E = DaemonError> = std::result::Result<T, E>;

/// Why a command of `agentrund` could not run.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum DaemonError {
    #[snafu(display("{reason}"))]
    Usage {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{}: {source}", path.display()))]
    Config {
        path: PathBuf,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {}", path.display()))]
    Io {
        what: String,
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the start is refused: {reason}"))]
    Refused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not supported on this host"))]
    Unsupported {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}"))]
    Component {
        what: String,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl DaemonError {
    /// A refusal of the start for `reason`.
    pub fn refused(reason: impl Into<String>) -> Self {
        RefusedSnafu {
            reason: reason.into(),
        }
        .build()
    }

    /// A failure of a composed crate while it did `what`.
    pub fn component(what: impl Into<String>, source: BoxError) -> Self {
        ComponentSnafu { what: what.into() }.into_error(source)
    }

    /// An I/O failure while it did `what` at `path`.
    pub fn io(what: impl Into<String>, path: impl Into<PathBuf>, error: std::io::Error) -> Self {
        IoSnafu {
            what: what.into(),
            path: path.into(),
        }
        .into_error(error)
    }
}

impl ErrorExt for DaemonError {
    fn status_code(&self) -> StatusCode {
        match self {
            DaemonError::Usage { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            DaemonError::Config { source, .. } | DaemonError::Component { source, .. } => {
                source.status_code()
            }
            DaemonError::Io { .. } | DaemonError::Refused { .. } => {
                StatusCode::Internal(InternalCode::StartFailed)
            }
            DaemonError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Boxes `error` as the failure of `what`.
pub(crate) fn boxed<E: ErrorExt + Send + Sync + 'static>(
    what: &str,
) -> impl FnOnce(E) -> DaemonError {
    move |error| DaemonError::component(what, BoxError::new(error))
}
