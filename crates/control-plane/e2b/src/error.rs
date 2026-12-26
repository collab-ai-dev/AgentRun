//! The facade's errors: what a native operation reports ([`NativeError`]) and what the facade answers
//! ([`FacadeError`]), each with the E2B answer it gives.

use std::any::Any;
use std::time::Duration;

use agentrun_domain::DomainError;
use agentrun_error::{
    BoxError, Condition, ErrorExt, HttpStatus, OperationKind, PublicAnswer, PublicCode, StatusCode,
    stack_trace_debug,
};
use agentrun_identity::{IdentityError, SandboxId};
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

    /// A field no request of the qualified SDK release has.
    #[snafu(display(
        "the field {field} is not served by this deployment, which is qualified with e2b=={}",
        crate::QUALIFIED_SDK
    ))]
    UnknownField {
        field: String,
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

    /// The template version runs the SDK daemon and names no release of it, which the SDK reads from the answer
    /// of a create.
    #[snafu(display(
        "the template version {template} pins no tools image that names its SDK daemon (envd) release: \
         register it again on a tools release that does"
    ))]
    NoRelease {
        template: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A connect to a sandbox that runs no SDK daemon.
    #[snafu(display(
        "sandbox {id} runs no SDK daemon (envd): its template's start does not set envd, so the native API \
         serves it"
    ))]
    RunsNoEnvd {
        id: String,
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

    /// A paused sandbox cannot resume as the call asks.
    #[snafu(display("{field}: sandbox {id} was paused with its memory, {why}"))]
    ResumesAsItWas {
        field: &'static str,
        id: SandboxId,
        why: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A version that starts at one size only, and a create that names another.
    #[snafu(display(
        "{field}: the template version {template} starts from a checkpoint alone, which has {has}"
    ))]
    OneSize {
        field: &'static str,
        template: String,
        has: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A key that named another create already.
    #[snafu(display("the Idempotency-Key {key} named another create"))]
    KeyMismatch {
        key: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The create that the key named goes on, longer than this call waits for it.
    #[snafu(display(
        "the create of the Idempotency-Key {key} is still running after {waited_secs} s"
    ))]
    KeyInProgress {
        key: String,
        waited_secs: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The create that the key named ended, and nobody knows whether it left a sandbox.
    #[snafu(display(
        "the outcome of the create of the Idempotency-Key {key} is not known: {message}"
    ))]
    KeyOutcomeUnknown {
        key: String,
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The tenant has as many creates with a key running as this replica keeps.
    #[snafu(display("{running} creates with an Idempotency-Key are running"))]
    KeysTaken {
        running: usize,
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

    /// A create whose sandbox runs, cannot be reached and could not be ended.
    #[snafu(display(
        "{}; the create left the sandbox {id}, which could not be ended (a kill of it is safe)",
        source.message()
    ))]
    LeftBehind {
        id: SandboxId,
        source: NativeError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A pause was refused and the sandbox goes on.
    #[snafu(display("sandbox {id} was not paused and still runs: {}", source.message()))]
    PauseRefused {
        id: SandboxId,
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

/// How long a client is told to wait after a call that waited out its [`crate::WaitPolicy`]: longer than what is
/// left of the SDK's own bound of 60 s. With less, the SDK sends the call once more, gives it up in the middle,
/// and its caller reads of a timeout and not of the sandbox's state.
const WAITED_IN_VAIN: Duration = Duration::from_secs(15);

/// E2B's word for an internal failure.
const INTERNAL: &str = "internal_server_error";

/// What the facade answers for an error: the E2B status, the cause in one word, the body's message, the
/// `Retry-After` seconds and whether the call may be sent again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct E2bAnswer {
    /// The HTTP status, which is also the body's `code`.
    pub status: u16,
    /// The body's `error_code`.
    pub error_code: &'static str,
    /// The body's `message`.
    pub message: String,
    /// `Retry-After` in whole seconds; set on 429 and 503 only.
    pub retry_after_secs: Option<u64>,
    /// `Should-Retry`: whether the same call, sent again as it is, can succeed and does nothing twice. A later
    /// release of the SDK sends a refused call again by itself, and without the header it goes by the status.
    pub should_retry: bool,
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

    /// Whether a native operation refused because the sandbox is in another state than the call found it in.
    pub(crate) fn is_conflict(&self) -> bool {
        let FacadeError::Native { kind, source, .. } = self else {
            return false;
        };
        matches!(
            source.answer(*kind).code,
            PublicCode::LifecycleConflict
                | PublicCode::ExplicitResumeRequired
                | PublicCode::OperationSuperseded
        )
    }

    /// Whether the call may have left something behind that nobody was told of.
    pub(crate) fn leaves_in_doubt(&self) -> bool {
        match self {
            FacadeError::Native { kind, source, .. } => {
                let is_ambiguous = matches!(
                    source.answer(*kind).code,
                    PublicCode::CreateOutcomeAmbiguous | PublicCode::OperationOutcomeAmbiguous
                );
                is_ambiguous || !source.sandbox_ids().is_empty()
            }
            FacadeError::LeftBehind { .. } | FacadeError::Derive { .. } => true,
            _ => false,
        }
    }

    /// The cause in one word: E2B's own where it has one, else the native code, else the facade's. The word
    /// `sandbox_snapshot_guest_agent_unresponsive` is never sent: a release of the SDK raises an exception of its
    /// own for it.
    pub fn error_code(&self) -> &'static str {
        match self {
            FacadeError::Invalid { .. }
            | FacadeError::InvalidField { .. }
            | FacadeError::InvalidIdentity { .. }
            | FacadeError::InvalidEgress { .. }
            | FacadeError::ResumesAsItWas { .. }
            | FacadeError::OneSize { .. }
            | FacadeError::Config { .. } => PublicCode::InvalidRequest.as_str(),
            FacadeError::FieldNotServed { .. } | FacadeError::UnknownField { .. } => {
                "field_not_served"
            }
            FacadeError::NoEnvd { .. } | FacadeError::NoRelease { .. } => "template_without_envd",
            FacadeError::RunsNoEnvd { .. } => "sandbox_without_envd",
            FacadeError::TooLarge { .. } => "request_too_large",
            FacadeError::Unauthenticated { .. } | FacadeError::MalformedKey { .. } => {
                PublicCode::Unauthenticated.as_str()
            }
            FacadeError::SandboxNotFound { .. } => PublicCode::NotFound.as_str(),
            FacadeError::SandboxPaused { .. } => "sandbox_paused",
            FacadeError::NotServed { .. } => "route_not_served",
            FacadeError::RateLimited { .. } | FacadeError::KeysTaken { .. } => {
                PublicCode::RateLimited.as_str()
            }
            FacadeError::KeyMismatch { .. } => "idempotency_request_mismatch",
            FacadeError::KeyInProgress { .. } => "idempotency_in_progress",
            FacadeError::KeyOutcomeUnknown { .. } => "idempotency_outcome_unknown",
            FacadeError::Native { kind, source, .. } => match source.answer(*kind).code {
                PublicCode::CapacityUnavailable => "sandbox_capacity_unavailable",
                PublicCode::Internal => INTERNAL,
                code => code.as_str(),
            },
            FacadeError::LeftBehind { .. } => "sandbox_left_behind",
            FacadeError::PauseRefused { .. } => "pause_refused",
            FacadeError::ArchiveFailed { .. } => "pause_failed",
            FacadeError::StillTransitioning { .. } => "sandbox_in_transition",
            FacadeError::UnknownRelease { .. } => "envd_release_unknown",
            FacadeError::NoDaemonFigures { .. } => "envd_figures_missing",
            FacadeError::Derive { .. } => INTERNAL,
        }
    }

    /// The E2B answer of this error.
    pub fn answer(&self) -> E2bAnswer {
        let second = Some(Duration::from_secs(1));
        let (status, message, wait, should_retry) = match self {
            FacadeError::Invalid { .. }
            | FacadeError::InvalidField { .. }
            | FacadeError::InvalidIdentity { .. }
            | FacadeError::InvalidEgress { .. }
            | FacadeError::FieldNotServed { .. }
            | FacadeError::UnknownField { .. }
            | FacadeError::NoEnvd { .. }
            | FacadeError::NoRelease { .. }
            | FacadeError::RunsNoEnvd { .. }
            | FacadeError::ResumesAsItWas { .. }
            | FacadeError::OneSize { .. }
            | FacadeError::MalformedKey { .. }
            | FacadeError::Config { .. } => (400, self.to_string(), None, false),
            FacadeError::KeyMismatch { .. } => (409, self.to_string(), None, false),
            // A call sent again joins the create, or reads what it made.
            FacadeError::KeyInProgress { .. } => (409, self.to_string(), None, true),
            FacadeError::KeyOutcomeUnknown { .. } => (422, self.to_string(), None, false),
            FacadeError::KeysTaken { .. } => (429, self.to_string(), second, true),
            FacadeError::TooLarge { .. } => (413, self.to_string(), None, false),
            FacadeError::Unauthenticated { .. } => (401, self.to_string(), None, false),
            FacadeError::SandboxNotFound { .. } | FacadeError::SandboxPaused { .. } => {
                (404, self.to_string(), None, false)
            }
            FacadeError::NotServed { .. } => (501, self.to_string(), None, false),
            FacadeError::RateLimited {
                retry_after_secs, ..
            } => (
                429,
                self.to_string(),
                Some(Duration::from_secs(*retry_after_secs)),
                true,
            ),
            FacadeError::Native { kind, source, .. } => {
                let answer = source.answer(*kind);
                (
                    matrix::e2b_status(answer),
                    native_message(source),
                    source.retry_after(),
                    answer.retryable,
                )
            }
            // A second create would leave a second sandbox: no release of the SDK sends a call again for a 500,
            // and some do for a 503 without a look at `Should-Retry`.
            FacadeError::LeftBehind { .. } => (500, self.to_string(), None, false),
            // Never the 409 that the SDK reads as success. A refusal that does not pass by itself (the guest's
            // own hook said no) is the program's to look at, not the SDK's to repeat.
            FacadeError::PauseRefused { source, .. } => (
                503,
                self.to_string(),
                source.retry_after(),
                source.answer(OperationKind::Other).retryable,
            ),
            FacadeError::ArchiveFailed {
                retryable,
                retry_after,
                ..
            } => (
                if *retryable { 503 } else { 500 },
                self.to_string(),
                *retry_after,
                *retryable,
            ),
            FacadeError::StillTransitioning { .. } => {
                (503, self.to_string(), Some(WAITED_IN_VAIN), true)
            }
            FacadeError::UnknownRelease { .. } | FacadeError::NoDaemonFigures { .. } => {
                (503, self.to_string(), second, true)
            }
            FacadeError::Derive { .. } => (500, self.to_string(), None, false),
        };
        let retry_after_secs = matches!(status, 429 | 503).then(|| retry_after_secs(wait));
        E2bAnswer {
            status,
            error_code: self.error_code(),
            message,
            retry_after_secs,
            should_retry,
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
            | FacadeError::UnknownField { .. }
            | FacadeError::NoEnvd { .. }
            | FacadeError::NoRelease { .. }
            | FacadeError::RunsNoEnvd { .. }
            | FacadeError::ResumesAsItWas { .. }
            | FacadeError::OneSize { .. }
            | FacadeError::TooLarge { .. }
            | FacadeError::InvalidEgress { .. }
            | FacadeError::MalformedKey { .. }
            | FacadeError::Config { .. } => public(PublicCode::InvalidRequest),
            FacadeError::InvalidField { source, .. } => source.status_code(),
            FacadeError::InvalidIdentity { source, .. } => source.status_code(),
            FacadeError::Unauthenticated { .. } => public(PublicCode::Unauthenticated),
            FacadeError::SandboxNotFound { .. } | FacadeError::SandboxPaused { .. } => {
                public(PublicCode::NotFound)
            }
            FacadeError::NotServed { .. } => public(PublicCode::UnsupportedCombination),
            FacadeError::RateLimited { .. } | FacadeError::KeysTaken { .. } => {
                public(PublicCode::RateLimited)
            }
            FacadeError::KeyMismatch { .. } | FacadeError::KeyInProgress { .. } => {
                public(PublicCode::IdempotencyConflict)
            }
            FacadeError::KeyOutcomeUnknown { .. } => public(PublicCode::CreateOutcomeAmbiguous),
            FacadeError::Native { source, .. }
            | FacadeError::LeftBehind { source, .. }
            | FacadeError::PauseRefused { source, .. } => source.status_code(),
            FacadeError::ArchiveFailed { retryable, .. } => StatusCode::Public(if *retryable {
                PublicAnswer::DEPENDENCY_AWAY
            } else {
                PublicCode::Internal.answer()
            }),
            FacadeError::StillTransitioning { .. } => public(PublicCode::OwnerUnavailable),
            FacadeError::UnknownRelease { .. } => StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY),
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
            FacadeError::Native { source, .. }
            | FacadeError::LeftBehind { source, .. }
            | FacadeError::PauseRefused { source, .. } => source.retry_after(),
            FacadeError::ArchiveFailed { retry_after, .. } => *retry_after,
            FacadeError::StillTransitioning { .. } => Some(WAITED_IN_VAIN),
            FacadeError::UnknownRelease { .. }
            | FacadeError::NoDaemonFigures { .. }
            | FacadeError::KeysTaken { .. } => Some(Duration::from_secs(1)),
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
