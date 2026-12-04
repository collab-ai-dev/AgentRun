//! The refusals the agent answers on the wire: a code, a message, and whether the same request
//! may succeed later.

use agentrun_guest_wire::{AgentError, AgentErrorCode};

/// A refusal with `code`; only `resource_exhausted` is retryable.
pub fn refusal(code: AgentErrorCode, message: impl Into<String>) -> AgentError {
    AgentError {
        code,
        message: message.into(),
        retryable: matches!(code, AgentErrorCode::ResourceExhausted),
    }
}

/// A refusal of `code` the same request may get past later.
pub fn retryable(code: AgentErrorCode, message: impl Into<String>) -> AgentError {
    AgentError {
        code,
        message: message.into(),
        retryable: true,
    }
}

/// `invalid_request`.
pub fn invalid(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::InvalidRequest, message)
}

/// `not_found`.
pub fn not_found(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::NotFound, message)
}

/// `conflict`.
pub fn conflict(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Conflict, message)
}

/// `permission_denied`.
pub fn denied(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::PermissionDenied, message)
}

/// `resource_exhausted`, retryable.
pub fn exhausted(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::ResourceExhausted, message)
}

/// `unsupported`.
pub fn unsupported(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Unsupported, message)
}

/// `indeterminate`.
pub fn indeterminate(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Indeterminate, message)
}

/// `internal`.
pub fn internal(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::Internal, message)
}

/// The refusal of a system call made for `action`.
pub fn io(action: &str, error: &std::io::Error) -> AgentError {
    use std::io::ErrorKind;
    let message = format!("cannot {action}: {error}");
    match error.kind() {
        ErrorKind::NotFound => not_found(message),
        ErrorKind::PermissionDenied => denied(message),
        ErrorKind::AlreadyExists => conflict(message),
        ErrorKind::InvalidInput | ErrorKind::InvalidFilename => invalid(message),
        ErrorKind::Unsupported => unsupported(message),
        _ => internal(message),
    }
}
