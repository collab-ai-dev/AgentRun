//! The mount server's error.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_origin::OriginError;
use snafu::{Location, Snafu};

use crate::protocol::Fault;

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

    #[snafu(display("{what} is damaged: {reason}"))]
    Damaged {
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
        source: OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the bytes of {key} that the cache lacks do not come"))]
    Lacking {
        key: String,
        fault: Fault,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the mount server answered: {message}"))]
    Answer {
        message: String,
        fault: Fault,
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

impl MountServerError {
    /// Whose the failure is.
    pub fn fault(&self) -> Fault {
        match self {
            MountServerError::Invalid { .. } => Fault::Request,
            MountServerError::Answer { fault, .. } | MountServerError::Lacking { fault, .. } => {
                *fault
            }
            MountServerError::Store { source, .. } => store_fault(source),
            _ => Fault::Host,
        }
    }

    /// The HTTP status of a store's refusal.
    pub fn store_status(&self) -> Option<u16> {
        match self {
            MountServerError::Store { source, .. } => source.http_status(),
            _ => None,
        }
    }

    /// Whether the store may take the same request later.
    pub fn is_transient(&self) -> bool {
        matches!(self, MountServerError::Store { source, .. } if source.fault().is_retryable())
    }

    /// The failure and every cause below it, in one line: a store's status and code are in a
    /// cause.
    pub fn chain(&self) -> String {
        let mut text = self.to_string();
        let mut cause = std::error::Error::source(self);
        while let Some(error) = cause {
            text.push_str(": ");
            text.push_str(&error.to_string());
            cause = error.source();
        }
        text
    }
}

/// Whose a store's refusal is: one of the credential, of the bucket's name or of its region is
/// the request's. A host whose clock is wrong is refused by the same status as a credential.
fn store_fault(error: &OriginError) -> Fault {
    let OriginError::Status { status, code, .. } = error else {
        return Fault::Host;
    };
    match (status, code.as_deref()) {
        (_, Some("RequestTimeTooSkewed")) => Fault::Host,
        (301 | 307 | 401 | 403 | 404, _)
        | (
            400,
            Some("InvalidBucketName" | "AuthorizationHeaderMalformed" | "InvalidAccessKeyId"),
        ) => Fault::Request,
        _ => Fault::Host,
    }
}

impl ErrorExt for MountServerError {
    fn status_code(&self) -> StatusCode {
        match self {
            MountServerError::Invalid { .. }
            | MountServerError::Answer {
                fault: Fault::Request,
                ..
            }
            | MountServerError::Lacking {
                fault: Fault::Request,
                ..
            } => StatusCode::Internal(InternalCode::InvalidRequest),
            MountServerError::Store { source, .. } if store_fault(source) == Fault::Request => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            MountServerError::Conflict { .. } => {
                StatusCode::Public(PublicCode::LifecycleConflict.answer())
            }
            MountServerError::Store { source, .. } => source.status_code(),
            MountServerError::File { .. }
            | MountServerError::Io { .. }
            | MountServerError::Damaged { .. }
            | MountServerError::Message { .. }
            | MountServerError::Unreachable { .. }
            | MountServerError::Lacking { .. }
            | MountServerError::Answer { .. } => StatusCode::Internal(InternalCode::BackingFailed),
        }
    }

    fn is_retryable(&self) -> bool {
        match self {
            MountServerError::Unreachable { .. } => true,
            other => other
                .status_code()
                .public_answer(agentrun_error::OperationKind::Other)
                .is_some_and(|answer| answer.retryable),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = MountServerError> = std::result::Result<T, E>;
