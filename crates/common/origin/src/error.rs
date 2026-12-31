//! The errors of this crate, and how a caller classifies them.

use std::any::Any;
use std::fmt;
use std::time::Duration;

use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

use crate::upload::OpenUpload;

/// What a failed request means for the caller's next step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    /// "Not now": a timeout, a broken connection, a stalled body, `408`, `425`, `429`, `5xx`. The
    /// same request may succeed later.
    NotNow,
    /// "Not here": `404`, `416`, a wrong interval or length, a bad redirect. The source does not
    /// hold what was asked; asking it again is pointless.
    NotHere,
    /// No usable credential yet: the request was not sent and spends no attempt.
    NotReady,
    /// `401` or `403`, and no fresh credential is awaited for it: the source leaves the read.
    CredentialRefused,
    /// A configuration, integrity or local failure that no retry changes.
    Permanent,
}

impl Fault {
    /// The fault of an HTTP status that is not a success.
    pub fn of_status(status: u16) -> Fault {
        match status {
            401 | 403 => Fault::CredentialRefused,
            408 | 425 | 429 | 500..=599 => Fault::NotNow,
            _ => Fault::NotHere,
        }
    }

    /// Whether a retry of the same request may succeed.
    pub fn is_retryable(self) -> bool {
        matches!(self, Fault::NotNow | Fault::NotReady)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Fault::NotNow => "not now",
            Fault::NotHere => "not here",
            Fault::NotReady => "not ready",
            Fault::CredentialRefused => "credential refused",
            Fault::Permanent => "permanent",
        })
    }
}

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum OriginError {
    #[snafu(display("the origin's configuration is refused: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot load the host's TLS roots"))]
    TlsRoots {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot build the request: {reason}"))]
    Request {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the connection to the origin failed"))]
    Transport {
        #[snafu(source)]
        error: hyper_util::client::legacy::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{host} has no address that may be dialled"))]
    AddressDenied {
        host: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the response body broke"))]
    Body {
        #[snafu(source)]
        error: hyper::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin did not answer {what} within {after:?}"))]
    Timeout {
        what: &'static str,
        after: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the response body delivered no byte for {after:?} and was given up"))]
    Stalled {
        after: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin answered {status} to {what}{}{}", code.as_deref().map(|c| format!(" ({c})")).unwrap_or_default(), request.as_deref().map(|id| format!(", its request {id}")).unwrap_or_default()))]
    Status {
        what: &'static str,
        status: u16,
        code: Option<String>,
        /// The name the store gave the request, where it gave one.
        request: Option<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin's answer to {what} is refused: {reason}"))]
    Refused {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no usable credential yet (credentials pending)"))]
    CredentialsPending {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is refused with status {status}{}: a fresh credential is awaited", code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default()))]
    CredentialAwaited {
        what: &'static str,
        status: u16,
        code: Option<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the credential source failed: {reason}"))]
    CredentialSource {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {path}"))]
    Io {
        what: &'static str,
        path: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the object's bytes are refused: {reason}"))]
    Integrity {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the upload stopped; upload {} can be resumed", upload.id))]
    UploadStopped {
        upload: OpenUpload,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the upload was given up by its caller"))]
    GivenUp {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("upload {upload_id} vanished before its completion"))]
    Vanished {
        upload_id: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read the tenure"))]
    Tenure {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a task of the origin client ended"))]
    Task {
        #[snafu(source)]
        error: tokio::task::JoinError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl OriginError {
    /// The HTTP status of an answer that was not a success.
    pub fn http_status(&self) -> Option<u16> {
        match self {
            OriginError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// What this failure means for the caller's next step.
    pub fn fault(&self) -> Fault {
        match self {
            OriginError::Transport { .. }
            | OriginError::Body { .. }
            | OriginError::Timeout { .. }
            | OriginError::Stalled { .. }
            | OriginError::Vanished { .. }
            | OriginError::GivenUp { .. }
            | OriginError::Task { .. } => Fault::NotNow,
            OriginError::Status { status, .. } => Fault::of_status(*status),
            OriginError::Refused { .. } => Fault::NotHere,
            OriginError::CredentialsPending { .. } | OriginError::CredentialAwaited { .. } => {
                Fault::NotReady
            }
            OriginError::CredentialSource { .. } => Fault::NotReady,
            OriginError::UploadStopped { source, .. } => match cause(source) {
                Some(cause) => cause.fault(),
                None if source.is_retryable() => Fault::NotNow,
                None => Fault::Permanent,
            },
            OriginError::Tenure { source, .. } => {
                if source.is_retryable() {
                    Fault::NotNow
                } else {
                    Fault::Permanent
                }
            }
            OriginError::Io { error, .. } => match error.kind() {
                std::io::ErrorKind::NotFound => Fault::NotHere,
                std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock => Fault::NotNow,
                _ => Fault::Permanent,
            },
            OriginError::Config { .. }
            | OriginError::TlsRoots { .. }
            | OriginError::Request { .. }
            | OriginError::AddressDenied { .. }
            | OriginError::Integrity { .. } => Fault::Permanent,
        }
    }

    /// The HTTP status the origin answered, if this is a status failure.
    pub fn status(&self) -> Option<u16> {
        match self {
            OriginError::Status { status, .. } => Some(*status),
            OriginError::UploadStopped { source, .. } => {
                cause(source).and_then(OriginError::status)
            }
            _ => None,
        }
    }

    /// Whether the origin said that it holds no object under the key it was asked. A bucket that is
    /// not there, a proxy's page and an interval past the end are other answers.
    pub fn is_no_such_key(&self) -> bool {
        matches!(
            self,
            OriginError::Status { status: 404, code: Some(code), .. } if code == "NoSuchKey"
        )
    }

    /// The upload a stopped multipart put leaves to resume, if any.
    pub fn resumable_upload(&self) -> Option<&OpenUpload> {
        match self {
            OriginError::UploadStopped { upload, .. } => Some(upload),
            _ => None,
        }
    }
}

impl ErrorExt for OriginError {
    fn status_code(&self) -> StatusCode {
        match self {
            OriginError::UploadStopped { source, .. } => source.status_code(),
            OriginError::Tenure { source, .. } => source.status_code(),
            OriginError::Integrity { .. } => {
                StatusCode::Public(PublicCode::PublicationFailed.answer())
            }
            OriginError::Config { .. } | OriginError::TlsRoots { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            _ => match self.fault() {
                Fault::NotHere => StatusCode::Internal(InternalCode::ArtifactUnavailable),
                Fault::NotNow | Fault::NotReady | Fault::CredentialRefused => {
                    StatusCode::Internal(InternalCode::RemoteUnavailable)
                }
                Fault::Permanent => StatusCode::Internal(InternalCode::BackingFailed),
            },
        }
    }

    fn is_retryable(&self) -> bool {
        self.fault().is_retryable()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The origin error a boxed error holds, if it holds one.
fn cause(boxed: &BoxError) -> Option<&OriginError> {
    boxed.inner().as_any().downcast_ref::<OriginError>()
}

/// The result of this crate.
pub type Result<T, E = OriginError> = std::result::Result<T, E>;

/// Refuses an origin's answer.
pub(crate) fn refused<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    RefusedSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

/// Refuses a configuration.
pub(crate) fn config<T>(reason: impl Into<String>) -> Result<T> {
    Err(config_error(reason))
}

/// The refusal of a configuration.
pub(crate) fn config_error(reason: impl Into<String>) -> OriginError {
    ConfigSnafu {
        reason: reason.into(),
    }
    .build()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
