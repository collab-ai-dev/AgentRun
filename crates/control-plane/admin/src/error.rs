//! The admin worker's errors: a call's failure ([`CallError`]) and the worker's own
//! ([`AdminError`]).

use std::any::Any;
use std::time::Duration;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use agentrun_internal_api::models::{InternalError, InternalErrorCode};
use snafu::{Location, Snafu};

/// A call to the store, a node or an API server that did not answer what was asked.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum CallError {
    /// No answer arrived: the call may or may not have happened.
    #[snafu(display("{what}: no answer: {reason}"))]
    Transport {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    /// No answer arrived within the call's deadline.
    #[snafu(display("{what}: no answer within {timeout_ms} ms"))]
    TimedOut {
        what: &'static str,
        timeout_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },
    /// The peer answered a refusal.
    #[snafu(display("{what}: refused with {status} {}: {}", body.code, body.message))]
    Refused {
        what: &'static str,
        status: u16,
        body: InternalError,
        retry_after_secs: Option<u64>,
        #[snafu(implicit)]
        location: Location,
    },
    /// The peer answered something that does not read as the route's model.
    #[snafu(display("{what}: the answer does not read: {reason}"))]
    Decode {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl CallError {
    /// A refusal with `code`, as a peer answers it.
    pub fn refused(
        what: &'static str,
        status: u16,
        code: InternalErrorCode,
        message: &str,
    ) -> Self {
        RefusedSnafu {
            what,
            status,
            body: InternalError {
                code,
                message: message.to_owned(),
                public_detail: None,
                retryable: status >= 500 || status == 429,
                request_id: agentrun_identity::Uuid::default(),
            },
            retry_after_secs: None,
        }
        .build()
    }

    /// A call that got no answer.
    pub fn transport(what: &'static str, reason: impl Into<String>) -> Self {
        TransportSnafu {
            what,
            reason: reason.into(),
        }
        .build()
    }

    /// The refusal's code, when the peer answered one.
    pub fn code(&self) -> Option<InternalErrorCode> {
        match self {
            CallError::Refused { body, .. } => Some(body.code),
            _ => None,
        }
    }

    /// The refusal's HTTP status, when the peer answered one.
    pub fn status(&self) -> Option<u16> {
        match self {
            CallError::Refused { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// The refusal's body, when the peer answered one.
    pub fn body(&self) -> Option<&InternalError> {
        match self {
            CallError::Refused { body, .. } => Some(body),
            _ => None,
        }
    }

    /// Whether the peer answered: a refusal says what happened; anything else does not.
    pub fn answered(&self) -> bool {
        matches!(self, CallError::Refused { .. })
    }

    /// Whether the call's outcome is unknown: no answer, or one that does not read.
    pub fn unknown(&self) -> bool {
        !self.answered()
    }

    /// Whether the peer refused with `code`.
    pub fn is(&self, code: InternalErrorCode) -> bool {
        self.code() == Some(code)
    }

    /// A refusal that is final: the same request will be refused again.
    pub fn is_final(&self) -> bool {
        match self {
            CallError::Refused { status, body, .. } => {
                !body.retryable && *status != 429 && *status < 500
            }
            _ => false,
        }
    }
}

impl ErrorExt for CallError {
    fn status_code(&self) -> StatusCode {
        match self {
            CallError::Transport { .. } | CallError::TimedOut { .. } => {
                StatusCode::Public(PublicCode::OwnerUnavailable.answer())
            }
            CallError::Refused { body, .. } => body
                .code
                .to_string()
                .parse::<PublicCode>()
                .map(|code| StatusCode::Public(code.answer()))
                .unwrap_or(StatusCode::Public(PublicCode::Internal.answer())),
            CallError::Decode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            CallError::Refused {
                retry_after_secs: Some(secs),
                ..
            } => Some(Duration::from_secs(*secs)),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The admin worker's own failures.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum AdminError {
    /// A setting is outside its bounds.
    #[snafu(display("invalid setting: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    /// A call failed.
    #[snafu(display("{what}"))]
    Call {
        what: &'static str,
        source: CallError,
        #[snafu(implicit)]
        location: Location,
    },
    /// The tenure is not held, or its lease has run out: a tenure's write is not sent.
    #[snafu(display("the cell tenure is not held"))]
    NotHolder {
        #[snafu(implicit)]
        location: Location,
    },
    /// An operation's lease is not held: a pass sends nothing more.
    #[snafu(display("the lease of operation {operation_id} is not held"))]
    LeaseLost {
        operation_id: agentrun_identity::Uuid,
        #[snafu(implicit)]
        location: Location,
    },
    /// A value read from a peer breaks a rule the worker relies on.
    #[snafu(display("{what}: {reason}"))]
    Malformed {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
    /// The derived state refused or failed.
    #[snafu(display("the derived state failed"))]
    Derived {
        source: agentrun_cp_derived::DerivedError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for AdminError {
    fn status_code(&self) -> StatusCode {
        match self {
            AdminError::Config { .. } | AdminError::Malformed { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            AdminError::Call { source, .. } => source.status_code(),
            AdminError::NotHolder { .. } | AdminError::LeaseLost { .. } => {
                StatusCode::Public(PublicCode::LifecycleConflict.answer())
            }
            AdminError::Derived { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The admin worker's result.
pub type Result<T, E = AdminError> = std::result::Result<T, E>;

/// A call's result.
pub type CallResult<T> = std::result::Result<T, CallError>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
