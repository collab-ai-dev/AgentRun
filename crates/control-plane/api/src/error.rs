//! The API server's errors: a public refusal, an internal code a peer answered, a peer that did not
//! answer, and the failures of boot and reload. Every public answer comes from the one table of
//! `agentrun-error`; an internal code is mapped by the operation that met it.

use std::any::Any;
use std::time::Duration;

use agentrun_error::{
    Condition, ErrorExt, InternalCode, OperationKind, PublicAnswer, PublicCode, StatusCode,
    stack_trace_debug,
};
use agentrun_identity::SandboxId;
use agentrun_internal_api::models::InternalErrorCode;
use snafu::{Location, Snafu};

/// Who answered a call, or failed to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Peer {
    /// The control store.
    Store,
    /// A node, by its ID.
    Node(String),
}

impl std::fmt::Display for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Peer::Store => f.write_str("the control store"),
            Peer::Node(node) => write!(f, "node {node}"),
        }
    }
}

/// An error of the API server.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ApiError {
    /// A refusal with its public answer.
    #[snafu(display("{message}"))]
    Refused {
        answer: PublicAnswer,
        message: String,
        sandbox_ids: Vec<SandboxId>,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A peer answered an error body.
    #[snafu(display("{peer} answered {code}: {message}"))]
    Answered {
        peer: Peer,
        code: InternalErrorCode,
        message: String,
        retryable: bool,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A peer did not answer: a transport error, a timeout, or an answer that does not decode.
    #[snafu(display("{peer} did not answer: {reason}"))]
    Unreachable {
        peer: Peer,
        reason: String,
        /// Whether the peer may have received the call.
        sent: bool,
        #[snafu(implicit)]
        location: Location,
    },

    /// A body of an internal route that does not decode as its model.
    #[snafu(display("the {what} does not decode"))]
    Decode {
        what: &'static str,
        source: agentrun_internal_api::boundary::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A configuration that cannot be served.
    #[snafu(display("the configuration is refused: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A secret file that cannot be read under the secret-file rules.
    #[snafu(display("cannot read the secret {what}"))]
    Secret {
        what: String,
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A file that cannot be read or written.
    #[snafu(display("cannot use the file {what}"))]
    File {
        what: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The ticket signing key cannot be loaded.
    #[snafu(display("cannot load the ticket signing key"))]
    TicketKey {
        source: agentrun_ticket::KeyError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The derived state refused its configuration or a write.
    #[snafu(display("the derived state refused"))]
    Derived {
        source: agentrun_cp_derived::DerivedError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The placement worker refused its configuration or a terms change.
    #[snafu(display("the placement worker refused"))]
    Placement {
        source: agentrun_cp_placement::PlacementError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A toolkit build's source that cannot be sealed.
    #[snafu(display("cannot seal the toolkit source"))]
    Seal {
        source: agentrun_internal_api::seal::SealError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A model that cannot be encoded.
    #[snafu(display("cannot encode the {what}"))]
    Encode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The crate's result.
pub type Result<T, E = ApiError> = std::result::Result<T, E>;

impl ApiError {
    /// A refusal with the default answer of `code`.
    #[track_caller]
    pub fn refused(code: PublicCode, message: impl Into<String>) -> Self {
        Self::answer(code.answer(), message)
    }

    /// A refusal with the answer `code` gives under `condition`.
    #[track_caller]
    pub fn refused_when(
        code: PublicCode,
        condition: Condition,
        message: impl Into<String>,
    ) -> Self {
        Self::answer(code.answer_when(condition), message)
    }

    /// A refusal with this public answer.
    #[track_caller]
    pub fn answer(answer: PublicAnswer, message: impl Into<String>) -> Self {
        RefusedSnafu {
            answer,
            message: message.into(),
            sandbox_ids: Vec::new(),
            retry_after: None,
        }
        .build()
    }

    /// A configuration refusal.
    #[track_caller]
    pub fn config(reason: impl Into<String>) -> Self {
        ConfigSnafu {
            reason: reason.into(),
        }
        .build()
    }

    /// The refusal naming every attempt a failed create may have left.
    pub fn with_sandbox_ids(mut self, ids: Vec<SandboxId>) -> Self {
        if let ApiError::Refused { sandbox_ids, .. } = &mut self {
            *sandbox_ids = ids;
        }
        self
    }

    /// The refusal advising a wait before a retry.
    pub fn with_retry_after(mut self, wait: Duration) -> Self {
        match &mut self {
            ApiError::Refused { retry_after, .. } | ApiError::Answered { retry_after, .. } => {
                *retry_after = Some(wait);
            }
            _ => {}
        }
        self
    }

    /// The same failure for another caller that waited for one question.
    pub fn for_another(&self) -> Self {
        match self {
            ApiError::Answered {
                peer,
                code,
                message,
                retryable,
                retry_after,
                location,
            } => ApiError::Answered {
                peer: peer.clone(),
                code: *code,
                message: message.clone(),
                retryable: *retryable,
                retry_after: *retry_after,
                location: *location,
            },
            ApiError::Unreachable {
                peer,
                reason,
                sent,
                location,
            } => ApiError::Unreachable {
                peer: peer.clone(),
                reason: reason.clone(),
                sent: *sent,
                location: *location,
            },
            other => ApiError::Refused {
                answer: other.public_answer(OperationKind::Other),
                message: other.public_message(OperationKind::Other),
                sandbox_ids: other.sandbox_ids().to_vec(),
                retry_after: other.retry_after(),
                location: snafu::location!(),
            },
        }
    }

    /// The public answer of the error for an operation of `kind`. An internal code that never
    /// reaches a client answers `internal`.
    pub fn public_answer(&self, kind: OperationKind) -> PublicAnswer {
        self.status_code()
            .public_answer(kind)
            .unwrap_or_else(|| PublicCode::Internal.answer())
    }

    /// The public code of the error for an operation of `kind`.
    pub fn public_code(&self, kind: OperationKind) -> PublicCode {
        self.public_answer(kind).code
    }

    /// The attempts a failed create names.
    pub fn sandbox_ids(&self) -> &[SandboxId] {
        match self {
            ApiError::Refused { sandbox_ids, .. } => sandbox_ids,
            _ => &[],
        }
    }

    /// The internal code a peer answered, if a peer answered one.
    pub fn peer_code(&self) -> Option<InternalErrorCode> {
        match self {
            ApiError::Answered { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Whether a peer gave no answer.
    pub fn is_unreachable(&self) -> bool {
        matches!(self, ApiError::Unreachable { .. })
    }

    /// Whether the peer did nothing of what it was asked: the call never reached it, or it
    /// recovers and refused the call before it looked at it.
    pub fn never_began(&self) -> bool {
        match self {
            ApiError::Unreachable { sent, .. } => !sent,
            ApiError::Answered {
                code, retryable, ..
            } => *code == InternalErrorCode::OwnerUnavailable && *retryable,
            _ => false,
        }
    }

    /// Whether a repeat gets the same refusal: somebody decided it, and says that it is not one to
    /// try again. A call without an answer is not final, whatever became of it.
    pub fn is_final(&self) -> bool {
        matches!(self, ApiError::Refused { .. } | ApiError::Answered { .. })
            && !self.public_answer(OperationKind::Other).retryable
    }

    /// The text a public body carries: the refusal's own message, and for a failure the server
    /// does not classify, a fixed text (the cause is logged, never answered).
    pub fn public_message(&self, kind: OperationKind) -> String {
        let answer = self.public_answer(kind);
        match self {
            ApiError::Refused { message, .. } => message.clone(),
            ApiError::Answered { code, message, .. } if tells_its_cause(*code, answer) => {
                message.clone()
            }
            _ if answer == PublicAnswer::DEPENDENCY_AWAY => DEPENDENCY_AWAY.to_owned(),
            _ => generic_message(answer.code).to_owned(),
        }
    }
}

/// Whether a peer's own text may stand in the body of `answer`: a failure this server or its peers
/// do not classify, and one of the node's machinery, are said in this server's words.
pub fn tells_its_cause(code: InternalErrorCode, answer: PublicAnswer) -> bool {
    answer.code != PublicCode::Internal
        && (answer != PublicAnswer::DEPENDENCY_AWAY
            || code == InternalErrorCode::CapacityUnavailable)
}

/// The text where something the request needs does not answer: which one is in the log.
pub const DEPENDENCY_AWAY: &str = "the control plane cannot answer this now; ask again";

/// The text of a code whose cause the body does not name.
pub fn generic_message(code: PublicCode) -> &'static str {
    match code {
        PublicCode::OwnerUnavailable => "the owner of the sandbox cannot be reached now",
        PublicCode::CapacityUnavailable => "no node can take the work now",
        PublicCode::ArtifactUnavailable => "an artifact cannot be read now",
        PublicCode::OperationOutcomeAmbiguous => {
            "a side effect may have happened and cannot be proven"
        }
        PublicCode::Restoring => "a restore of the sandbox is pending",
        _ => "the server could not complete the request",
    }
}

/// The status of an internal error body a peer answered: a code with a public spelling keeps its
/// row (and the condition its retryability names); any other is an internal code whose answer
/// depends on the operation that met it.
pub fn peer_status(code: InternalErrorCode, retryable: bool) -> StatusCode {
    let text = code.to_string();
    if let Ok(public) = text.parse::<PublicCode>() {
        let answer = match (public, retryable) {
            (PublicCode::LifecycleConflict, true) => public.answer_when(Condition::TransientState),
            (PublicCode::SnapshotNotReady, true) => public.answer_when(Condition::BeingPrepared),
            (PublicCode::NotCapturable, true) => public.answer_when(Condition::BusyHolder),
            (PublicCode::Internal, true) => PublicAnswer::DEPENDENCY_AWAY,
            _ => public.answer(),
        };
        return StatusCode::Public(answer);
    }
    match text.parse::<InternalCode>() {
        Ok(internal) => StatusCode::Internal(internal),
        Err(_) => StatusCode::Public(if retryable {
            PublicAnswer::DEPENDENCY_AWAY
        } else {
            PublicCode::Internal.answer()
        }),
    }
}

impl ErrorExt for ApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            ApiError::Refused { answer, .. } => StatusCode::Public(*answer),
            ApiError::Answered {
                code, retryable, ..
            } => peer_status(*code, *retryable),
            ApiError::Unreachable { peer, .. } => match peer {
                Peer::Node(_) => StatusCode::Public(PublicCode::OwnerUnavailable.answer()),
                Peer::Store => StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY),
            },
            ApiError::Decode { source, .. } => source.status_code(),
            ApiError::Derived { source, .. } => source.status_code(),
            ApiError::Placement { source, .. } => source.status_code(),
            ApiError::Seal { source, .. } => source.status_code(),
            ApiError::Config { .. }
            | ApiError::Secret { .. }
            | ApiError::File { .. }
            | ApiError::TicketKey { .. }
            | ApiError::Encode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            ApiError::Refused { retry_after, .. } | ApiError::Answered { retry_after, .. } => {
                *retry_after
            }
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The facade's error of a native operation that failed with `error`.
pub fn native(error: ApiError, kind: OperationKind) -> agentrun_cp_e2b::NativeError {
    let answer = error.public_answer(kind);
    let mut native = agentrun_cp_e2b::NativeError::refused(answer, error.public_message(kind))
        .with_sandbox_ids(error.sandbox_ids().to_vec());
    if let Some(wait) = error.retry_after() {
        native = native.with_retry_after(wait);
    }
    native
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
