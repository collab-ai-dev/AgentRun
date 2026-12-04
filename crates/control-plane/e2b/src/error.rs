//! The facade's errors: what a native operation reports ([`NativeError`]) and what the facade answers
//! ([`FacadeError`]), each with the E2B answer it gives.

use std::any::Any;
use std::time::Duration;

use agentrun_domain::DomainError;
use agentrun_error::{
    BoxError, Condition, ErrorExt, HttpStatus, OperationKind, PublicAnswer, PublicCode, StatusCode,
    stack_trace_debug,
};
use agentrun_identity::{IdentityError, SandboxId, TenantId};
use agentrun_network_policy::PolicyError;
use snafu::{IntoError, Location, Snafu};

use crate::matrix;

/// A native operation's failure, as the backend reports it.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum NativeError {
    /// The native route's refusal: its public answer and message, the attempts a failed create may have
    /// left, and the wait a retryable answer advises.
    #[snafu(display("{message}"))]
    Refused {
        answer: PublicAnswer,
        message: String,
        sandbox_ids: Vec<SandboxId>,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// Any other error of the model; its status code decides the answer.
    #[snafu(display("the native operation failed"))]
    Failed {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl NativeError {
    /// A refusal with this public answer.
    #[track_caller]
    pub fn refused(answer: PublicAnswer, message: impl Into<String>) -> Self {
        RefusedSnafu {
            answer,
            message: message.into(),
            sandbox_ids: Vec::new(),
            retry_after: None,
        }
        .build()
    }

    /// A refusal with the default answer of `code`.
    #[track_caller]
    pub fn code(code: PublicCode, message: impl Into<String>) -> Self {
        Self::refused(code.answer(), message)
    }

    /// A refusal with the answer `code` gives under `condition`.
    #[track_caller]
    pub fn code_when(code: PublicCode, condition: Condition, message: impl Into<String>) -> Self {
        Self::refused(code.answer_when(condition), message)
    }

    /// Any other error of the model.
    #[track_caller]
    pub fn failed(source: BoxError) -> Self {
        FailedSnafu.into_error(source)
    }

    /// The refusal naming every attempt a failed create may have left.
    pub fn with_sandbox_ids(mut self, ids: Vec<SandboxId>) -> Self {
        if let NativeError::Refused { sandbox_ids, .. } = &mut self {
            *sandbox_ids = ids;
        }
        self
    }

    /// The refusal advising a wait before a retry.
    pub fn with_retry_after(mut self, wait: Duration) -> Self {
        if let NativeError::Refused { retry_after, .. } = &mut self {
            *retry_after = Some(wait);
        }
        self
    }

    /// The public answer of the failure for an operation of `kind`. An internal code that never reaches a
    /// client answers `internal`.
    pub fn answer(&self, kind: OperationKind) -> PublicAnswer {
        self.status_code()
            .public_answer(kind)
            .unwrap_or(PublicCode::Internal.answer())
    }

    /// The attempts a failed create may have left; a delete of each is safe.
    pub fn sandbox_ids(&self) -> &[SandboxId] {
        match self {
            NativeError::Refused { sandbox_ids, .. } => sandbox_ids,
            NativeError::Failed { .. } => &[],
        }
    }

    /// The text the E2B body carries.
    pub fn message(&self) -> String {
        match self {
            NativeError::Refused { message, .. } => message.clone(),
            NativeError::Failed { source, .. } => source.to_string(),
        }
    }
}

impl ErrorExt for NativeError {
    fn status_code(&self) -> StatusCode {
        match self {
            NativeError::Refused { answer, .. } => StatusCode::Public(*answer),
            NativeError::Failed { source, .. } => source.status_code(),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            NativeError::Refused { retry_after, .. } => *retry_after,
            NativeError::Failed { source, .. } => source.retry_after(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// An error the facade answers.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum FacadeError {
    /// A request the facade refuses before any native operation.
    #[snafu(display("{reason}"))]
    Invalid {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A field that breaks a rule of the shared vocabulary.
    #[snafu(display("{field}: {source}"))]
    InvalidField {
        field: &'static str,
        source: DomainError,
        #[snafu(implicit)]
        location: Location,
    },

    /// An identity in a field that does not parse.
    #[snafu(display("{field}: {source}"))]
    InvalidIdentity {
        field: &'static str,
        source: IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    /// An egress entry that is not an address, a CIDR or a domain pattern.
    #[snafu(display("{field}: {source}"))]
    InvalidEgress {
        field: &'static str,
        source: PolicyError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A field the facade does not serve.
    #[snafu(display("{field} is not supported by this deployment"))]
    FieldNotServed {
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// The template version does not run the SDK daemon.
    #[snafu(display(
        "the template version {template} does not run the SDK daemon (envd): its start does not set envd"
    ))]
    NoEnvd {
        template: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A body above the limit.
    #[snafu(display("the body is larger than {limit} bytes"))]
    TooLarge {
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    /// No key, a malformed key, or a key no tenant holds.
    #[snafu(display("{reason}"))]
    Unauthenticated {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// No such sandbox for the caller: an ID that does not parse, another tenant's, or one that ended.
    #[snafu(display("sandbox {id} not found"))]
    SandboxNotFound {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The call needs a running sandbox and the sandbox is paused.
    #[snafu(display("sandbox {id} is paused"))]
    SandboxPaused {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A route or a method this deployment does not serve.
    #[snafu(display("{method} {path} is not served by this deployment"))]
    NotServed {
        method: String,
        path: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The tenant's rate budget of the route's group is spent.
    #[snafu(display("rate limited: retry after {retry_after_secs} s"))]
    RateLimited {
        retry_after_secs: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// A native operation failed.
    #[snafu(display("{operation} failed"))]
    Native {
        operation: &'static str,
        kind: OperationKind,
        source: NativeError,
        #[snafu(implicit)]
        location: Location,
    },

    /// An archived pause's operation ended without success.
    #[snafu(display("the pause of sandbox {id} did not complete: {message}"))]
    ArchiveFailed {
        id: String,
        message: String,
        retryable: bool,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A sandbox or an operation was still in a transition when the wait ended.
    #[snafu(display("sandbox {id} is still {what} after {waited_secs} s"))]
    StillTransitioning {
        id: String,
        what: &'static str,
        waited_secs: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The tools catalog does not know the sandbox's tools release yet.
    #[snafu(display("the SDK daemon release of sandbox {id} is not known yet"))]
    UnknownRelease {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The guest daemon reported no figures.
    #[snafu(display("sandbox {id} reported no SDK daemon figures yet"))]
    NoDaemonFigures {
        id: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A key of a key file is not an E2B key.
    #[snafu(display("an E2B API key is not `e2b_` followed by 64 lower-case hexadecimal digits"))]
    MalformedKey {
        #[snafu(implicit)]
        location: Location,
    },

    /// One key is configured for two tenants, or twice.
    #[snafu(display("an E2B API key is configured twice"))]
    DuplicateKey {
        #[snafu(implicit)]
        location: Location,
    },

    /// A tenant names more than one key.
    #[snafu(display("tenant {tenant} has more than one E2B API key"))]
    TenantKeyTwice {
        tenant: TenantId,
        #[snafu(implicit)]
        location: Location,
    },

    /// A key equals the token of another identity.
    #[snafu(display("an E2B API key equals another identity's token"))]
    KeyIsToken {
        #[snafu(implicit)]
        location: Location,
    },

    /// A configuration value that breaks its rule.
    #[snafu(display("invalid {what}: {reason}"))]
    Config {
        what: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// A value the facade derived does not fit its own type: a defect.
    #[snafu(display("cannot build the {what}"))]
    Derive {
        what: &'static str,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

/// What the facade answers for an error: the E2B status, the body's message and the `Retry-After` seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct E2bAnswer {
    /// The HTTP status, which is also the body's `code`.
    pub status: u16,
    /// The body's `message`.
    pub message: String,
    /// `Retry-After` in whole seconds; set on 429 and 503 only.
    pub retry_after_secs: Option<u64>,
}

impl FacadeError {
    /// Wraps a native failure of `operation`.
    #[track_caller]
    pub(crate) fn native(
        operation: &'static str,
        kind: OperationKind,
        source: NativeError,
    ) -> Self {
        NativeSnafu { operation, kind }.into_error(source)
    }

    /// The E2B answer of this error.
    pub fn answer(&self) -> E2bAnswer {
        let (status, message, wait) = match self {
            FacadeError::Invalid { .. }
            | FacadeError::InvalidField { .. }
            | FacadeError::InvalidIdentity { .. }
            | FacadeError::InvalidEgress { .. }
            | FacadeError::FieldNotServed { .. }
            | FacadeError::NoEnvd { .. }
            | FacadeError::MalformedKey { .. }
            | FacadeError::DuplicateKey { .. }
            | FacadeError::TenantKeyTwice { .. }
            | FacadeError::KeyIsToken { .. }
            | FacadeError::Config { .. } => (400, self.to_string(), None),
            FacadeError::TooLarge { .. } => (413, self.to_string(), None),
            FacadeError::Unauthenticated { .. } => (401, self.to_string(), None),
            FacadeError::SandboxNotFound { .. } | FacadeError::SandboxPaused { .. } => {
                (404, self.to_string(), None)
            }
            FacadeError::NotServed { .. } => (501, self.to_string(), None),
            FacadeError::RateLimited {
                retry_after_secs, ..
            } => (
                429,
                self.to_string(),
                Some(Duration::from_secs(*retry_after_secs)),
            ),
            FacadeError::Native { kind, source, .. } => {
                let status = matrix::e2b_status(source.answer(*kind));
                (status, native_message(source), source.retry_after())
            }
            FacadeError::ArchiveFailed {
                retryable,
                retry_after,
                ..
            } => (
                if *retryable { 503 } else { 500 },
                self.to_string(),
                *retry_after,
            ),
            FacadeError::StillTransitioning { .. } => (503, self.to_string(), None),
            FacadeError::UnknownRelease { .. } | FacadeError::NoDaemonFigures { .. } => {
                (503, self.to_string(), Some(Duration::from_secs(1)))
            }
            FacadeError::Derive { .. } => (500, self.to_string(), None),
        };
        let retry_after_secs = matches!(status, 429 | 503).then(|| retry_after_secs(wait));
        E2bAnswer {
            status,
            message,
            retry_after_secs,
        }
    }
}

/// A native message, naming every attempt a failed create may have left.
fn native_message(source: &NativeError) -> String {
    let message = source.message();
    let ids = source.sandbox_ids();
    if ids.is_empty() {
        return message;
    }
    let names: Vec<String> = ids.iter().map(ToString::to_string).collect();
    format!(
        "{message}; sandboxes this create may have left (a kill of each is safe): {}",
        names.join(", ")
    )
}

/// Whole seconds, at least 1, rounded up; 1 where no wait is advised.
fn retry_after_secs(wait: Option<Duration>) -> u64 {
    wait.map_or(1, |wait| {
        let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        secs.max(1)
    })
}

impl ErrorExt for FacadeError {
    fn status_code(&self) -> StatusCode {
        let public = |code: PublicCode| StatusCode::Public(code.answer());
        match self {
            FacadeError::Invalid { .. }
            | FacadeError::FieldNotServed { .. }
            | FacadeError::NoEnvd { .. }
            | FacadeError::TooLarge { .. }
            | FacadeError::InvalidEgress { .. }
            | FacadeError::MalformedKey { .. }
            | FacadeError::DuplicateKey { .. }
            | FacadeError::TenantKeyTwice { .. }
            | FacadeError::KeyIsToken { .. }
            | FacadeError::Config { .. } => public(PublicCode::InvalidRequest),
            FacadeError::InvalidField { source, .. } => source.status_code(),
            FacadeError::InvalidIdentity { source, .. } => source.status_code(),
            FacadeError::Unauthenticated { .. } => public(PublicCode::Unauthenticated),
            FacadeError::SandboxNotFound { .. } | FacadeError::SandboxPaused { .. } => {
                public(PublicCode::NotFound)
            }
            FacadeError::NotServed { .. } => public(PublicCode::UnsupportedCombination),
            FacadeError::RateLimited { .. } => public(PublicCode::RateLimited),
            FacadeError::Native { source, .. } => source.status_code(),
            FacadeError::ArchiveFailed { retryable, .. } => StatusCode::Public(if *retryable {
                PublicCode::Internal.answer_when(Condition::RetryableDependency)
            } else {
                PublicCode::Internal.answer()
            }),
            FacadeError::StillTransitioning { .. } => public(PublicCode::OwnerUnavailable),
            FacadeError::UnknownRelease { .. } => {
                StatusCode::Public(PublicCode::Internal.answer_when(Condition::RetryableDependency))
            }
            FacadeError::NoDaemonFigures { .. } => StatusCode::Public(PublicAnswer {
                code: PublicCode::SandboxNotReady,
                status: HttpStatus::SERVICE_UNAVAILABLE,
                retryable: true,
            }),
            FacadeError::Derive { source, .. } => source.status_code(),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            FacadeError::RateLimited {
                retry_after_secs, ..
            } => Some(Duration::from_secs(*retry_after_secs)),
            FacadeError::Native { source, .. } => source.retry_after(),
            FacadeError::ArchiveFailed { retry_after, .. } => *retry_after,
            FacadeError::UnknownRelease { .. } | FacadeError::NoDaemonFigures { .. } => {
                Some(Duration::from_secs(1))
            }
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = FacadeError> = std::result::Result<T, E>;

/// Refuses a request with a reason the E2B body carries.
#[track_caller]
pub(crate) fn invalid<T>(reason: impl Into<String>) -> Result<T> {
    InvalidSnafu {
        reason: reason.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
