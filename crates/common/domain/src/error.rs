//! The errors of the domain vocabulary.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum DomainError {
    /// A value breaks a field rule.
    #[snafu(display("invalid {what}: {reason}"))]
    Invalid {
        what: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// One named member of a value breaks its rule.
    #[snafu(display("invalid {what} {member:?}: {reason}"))]
    Member {
        what: &'static str,
        member: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// Valid values that cannot be combined, or a feature the target does not offer.
    #[snafu(display("unsupported {what}: {reason}"))]
    Unsupported {
        what: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// An identity inside the value does not parse.
    #[snafu(display("invalid {what}"))]
    Identity {
        what: &'static str,
        source: IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A generated model could not be encoded as JSON for its digest.
    #[snafu(display("cannot encode the {what} as JSON"))]
    Encode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A create has no time left to give a node.
    #[snafu(display(
        "no budget is left: the timeout is {timeout_ms} ms and {spent_ms} ms are spent"
    ))]
    BudgetExhausted {
        timeout_ms: u64,
        spent_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// A create arrived after the last instant at which it may be admitted.
    #[snafu(display("the request is late: not after {not_after_unix_ms}, now {now_unix_ms}"))]
    Late {
        not_after_unix_ms: u64,
        now_unix_ms: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for DomainError {
    fn status_code(&self) -> StatusCode {
        match self {
            DomainError::Invalid { .. } | DomainError::Member { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            DomainError::Unsupported { .. } => {
                StatusCode::Public(PublicCode::UnsupportedCombination.answer())
            }
            DomainError::Identity { source, .. } => source.status_code(),
            DomainError::Encode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
            DomainError::BudgetExhausted { .. } => {
                StatusCode::Internal(InternalCode::BudgetExhausted)
            }
            DomainError::Late { .. } => StatusCode::Internal(InternalCode::RequestDeadlineExceeded),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = DomainError> = std::result::Result<T, E>;

/// Refuses a value that breaks a field rule (`invalid_request`).
pub(crate) fn invalid<T>(what: &'static str, reason: &'static str) -> Result<T> {
    InvalidSnafu { what, reason }.fail()
}

/// The most characters of a member's name a refusal repeats.
const MEMBER_ECHO_MAX: usize = 64;

/// Refuses the member `member` of a value (`invalid_request`), its name cut to 64 characters.
pub(crate) fn invalid_member<T>(
    what: &'static str,
    member: &str,
    reason: &'static str,
) -> Result<T> {
    let member: String = member.chars().take(MEMBER_ECHO_MAX).collect();
    MemberSnafu {
        what,
        member,
        reason,
    }
    .fail()
}

/// Refuses values that cannot be combined (`unsupported_combination`).
pub(crate) fn unsupported<T>(what: &'static str, reason: &'static str) -> Result<T> {
    UnsupportedSnafu { what, reason }.fail()
}
