//! The interfaces' error: a refusal of a request before the engine, or the engine's own answer,
//! each with its closed code.

use std::any::Any;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_node::{EngineError, LaneError};
use snafu::{Location, Snafu};

/// What a refused request waits before it is asked again, where nothing names a wait.
pub const NOT_SERVING_RETRY_AFTER: Duration = Duration::from_secs(1);

/// An error of the node's interfaces.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum NodeApiError {
    #[snafu(display("{source}"))]
    Engine {
        source: EngineError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{source}"))]
    Lane {
        source: LaneError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{source}"))]
    Body {
        source: agentrun_internal_api::boundary::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid request: {what}"))]
    Invalid {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid {what}: {source}"))]
    Identity {
        what: &'static str,
        source: agentrun_identity::IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid request: {source}"))]
    Domain {
        source: agentrun_domain::DomainError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("unsupported here: {what}"))]
    Unsupported {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}"))]
    Refused {
        code: InternalCode,
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not here"))]
    NotFound {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} ended"))]
    Gone {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("unknown action {action}"))]
    UnknownAction {
        action: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the credential does not verify: {why}"))]
    Unauthenticated {
        why: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node is in its {phase} phase"))]
    NotServing {
        phase: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the request names another incarnation of this node"))]
    StaleInstance {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the request names another run of {sandbox}"))]
    StaleRun {
        sandbox: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket was not issued: {source}"))]
    Ticket {
        source: agentrun_ticket::IssueError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot encode {what}"))]
    Encode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the fact wire refused: {source}"))]
    FactWire {
        source: agentrun_fact_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the capacity bookkeeping failed: {source}"))]
    Launch {
        source: agentrun_launch::LaunchError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot resolve {what}: {error}"))]
    Resolve {
        what: &'static str,
        #[snafu(source)]
        error: agentrun_error::BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node store failed: {source}"))]
    Store {
        source: agentrun_node_store::StoreError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl NodeApiError {
    /// An invalid request.
    pub(crate) fn invalid(what: impl Into<String>) -> Self {
        InvalidSnafu { what: what.into() }.build()
    }

    /// An operation this node does not offer.
    pub(crate) fn unsupported(what: impl Into<String>) -> Self {
        UnsupportedSnafu { what: what.into() }.build()
    }

    /// A refusal of a closed internal code.
    pub(crate) fn refused(code: InternalCode, what: impl Into<String>) -> Self {
        RefusedSnafu {
            code,
            what: what.into(),
        }
        .build()
    }

    /// Something the node does not hold.
    pub(crate) fn not_found(what: impl Into<String>) -> Self {
        NotFoundSnafu { what: what.into() }.build()
    }

    /// Something whose run ended and whose final record the node still holds.
    pub(crate) fn gone(what: impl Into<String>) -> Self {
        GoneSnafu { what: what.into() }.build()
    }

    /// The engine's error, where this is one.
    pub fn engine(&self) -> Option<&EngineError> {
        match self {
            NodeApiError::Engine { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<EngineError> for NodeApiError {
    fn from(source: EngineError) -> Self {
        EngineSnafu.into_error(source)
    }
}

impl From<LaneError> for NodeApiError {
    fn from(source: LaneError) -> Self {
        LaneSnafu.into_error(source)
    }
}

use snafu::IntoError;

impl ErrorExt for NodeApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            NodeApiError::Engine { source, .. } => source.status_code(),
            NodeApiError::Lane { source, .. } => source.status_code(),
            NodeApiError::Body { source, .. } => source.status_code(),
            NodeApiError::Identity { source, .. } => source.status_code(),
            NodeApiError::Domain { source, .. } => source.status_code(),
            NodeApiError::Ticket { source, .. } => source.status_code(),
            NodeApiError::FactWire { source, .. } => source.status_code(),
            NodeApiError::Launch { source, .. } => source.status_code(),
            NodeApiError::Store { source, .. } => source.status_code(),
            NodeApiError::Resolve { error, .. } => error.status_code(),
            NodeApiError::Invalid { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            NodeApiError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            NodeApiError::Refused { code, .. } => StatusCode::Internal(*code),
            NodeApiError::NotFound { .. } => StatusCode::Public(PublicCode::NotFound.answer()),
            NodeApiError::Gone { .. } => StatusCode::Public(PublicCode::Gone.answer()),
            NodeApiError::UnknownAction { .. } => StatusCode::Internal(InternalCode::Unsupported),
            NodeApiError::Unauthenticated { .. } => {
                StatusCode::Public(PublicCode::Unauthenticated.answer())
            }
            NodeApiError::NotServing { .. } => {
                StatusCode::Public(PublicCode::OwnerUnavailable.answer())
            }
            NodeApiError::StaleInstance { .. } => StatusCode::Internal(InternalCode::StaleInstance),
            NodeApiError::StaleRun { .. } => StatusCode::Internal(InternalCode::StaleRun),
            NodeApiError::Encode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn is_retryable(&self) -> bool {
        match self {
            NodeApiError::Engine { source, .. } => source.is_retryable(),
            NodeApiError::Lane { source, .. } => source.is_retryable(),
            NodeApiError::Store { source, .. } => source.is_retryable(),
            NodeApiError::Resolve { error, .. } => error.is_retryable(),
            NodeApiError::NotServing { .. } => true,
            _ => self
                .status_code()
                .public_answer(agentrun_error::OperationKind::Other)
                .is_some_and(|answer| answer.retryable),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            NodeApiError::Engine { source, .. } => source.retry_after(),
            NodeApiError::Store { source, .. } => source.retry_after(),
            NodeApiError::Resolve { error, .. } => error.retry_after(),
            NodeApiError::NotServing { .. } => Some(NOT_SERVING_RETRY_AFTER),
            _ => None,
        }
    }

    fn public_detail(&self) -> Option<String> {
        self.engine().and_then(ErrorExt::public_detail)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the interfaces.
pub type Result<T, E = NodeApiError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
