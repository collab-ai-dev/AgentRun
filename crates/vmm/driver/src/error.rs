//! The driver's error: every failure carries its side-effect disposition, so a caller never
//! infers one from the error.

use std::any::Any;
use std::time::Duration;

use agentrun_error::{
    BoxError, Disposition, ErrorExt, InternalCode, StatusCode, stack_trace_debug,
};
use agentrun_vmm_ir::VmmIrError;
use snafu::{IntoError, Location, Snafu};

/// A driver call's failure.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub))]
pub enum DriverError {
    /// A preflight, a network hand-off or a validation refuses: nothing started.
    #[snafu(display("{operation} is unsupported: {reason}"))]
    Unsupported {
        operation: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A lent endpoint no longer matches what the node observed at preparation (a conflict).
    #[snafu(display("the endpoint {endpoint} is stale: {reason}"))]
    StaleEndpoint {
        endpoint: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VM description refuses.
    #[snafu(display("{operation}: the VM description refuses"))]
    Description {
        operation: &'static str,
        source: VmmIrError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A restarted node may not adopt the VMM: its claim, its process or its mode differs.
    #[snafu(display("the VMM {backend_id} is not adopted: {reason}"))]
    AdoptionRefused {
        backend_id: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A CPU template catalog cannot be qualified on this host.
    #[snafu(display("CPU templates: {reason}"))]
    CpuTemplate {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VMM or the host failed the call; the disposition says what is known of its effect.
    #[snafu(display("{operation} failed ({disposition}): {reason}"))]
    Failed {
        operation: &'static str,
        disposition: Disposition,
        reason: String,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A call to the host failed.
    #[snafu(display("{operation} failed ({disposition})"))]
    Io {
        operation: &'static str,
        disposition: Disposition,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The VMM did not answer within the call's bound.
    #[snafu(display("{operation} timed out after {} ms ({disposition})", waited.as_millis()))]
    TimedOut {
        operation: &'static str,
        waited: Duration,
        disposition: Disposition,
        #[snafu(implicit)]
        location: Location,
    },

    /// A backend's own error, with the disposition the backend classified.
    #[snafu(display("{operation} failed ({disposition})"))]
    Backend {
        operation: &'static str,
        disposition: Disposition,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl DriverError {
    /// The side-effect disposition of the failed call.
    pub fn disposition(&self) -> Disposition {
        match self {
            DriverError::Unsupported { .. }
            | DriverError::StaleEndpoint { .. }
            | DriverError::Description { .. }
            | DriverError::AdoptionRefused { .. }
            | DriverError::CpuTemplate { .. } => Disposition::NotApplied,
            DriverError::Failed { disposition, .. }
            | DriverError::Io { disposition, .. }
            | DriverError::TimedOut { disposition, .. }
            | DriverError::Backend { disposition, .. } => *disposition,
        }
    }

    /// A refusal of an operation the backend does not offer: `not_applied`.
    pub fn unsupported(operation: &'static str, reason: impl Into<String>) -> Self {
        UnsupportedSnafu {
            operation,
            reason: reason.into(),
        }
        .build()
    }

    /// A failure of the VMM or the host, with its disposition.
    pub fn failed(
        operation: &'static str,
        disposition: Disposition,
        reason: impl Into<String>,
    ) -> Self {
        FailedSnafu {
            operation,
            disposition,
            reason: reason.into(),
            retry_after: None,
        }
        .build()
    }

    /// A `not_applied` failure the caller may retry after `wait`.
    pub fn retry_after(operation: &'static str, wait: Duration, reason: impl Into<String>) -> Self {
        FailedSnafu {
            operation,
            disposition: Disposition::NotApplied,
            reason: reason.into(),
            retry_after: Some(wait),
        }
        .build()
    }

    /// The failure of a host call, with its disposition.
    pub fn io(operation: &'static str, disposition: Disposition, error: std::io::Error) -> Self {
        IoSnafu {
            operation,
            disposition,
        }
        .into_error(error)
    }
}

impl ErrorExt for DriverError {
    fn status_code(&self) -> StatusCode {
        match self {
            DriverError::Unsupported { .. } | DriverError::CpuTemplate { .. } => {
                StatusCode::Internal(InternalCode::Unsupported)
            }
            DriverError::StaleEndpoint { .. } => StatusCode::Internal(InternalCode::Conflict),
            DriverError::Description { source, .. } => source.status_code(),
            DriverError::AdoptionRefused { .. } => StatusCode::Internal(InternalCode::VmmFailed),
            DriverError::Backend {
                source,
                disposition,
                ..
            } => match disposition {
                Disposition::NotApplied | Disposition::StillRunning => source.status_code(),
                _ => StatusCode::Internal(InternalCode::Ambiguous),
            },
            DriverError::Failed { disposition, .. }
            | DriverError::Io { disposition, .. }
            | DriverError::TimedOut { disposition, .. } => match disposition {
                // A known outcome is a host fault the caller may retry by its cause.
                Disposition::NotApplied | Disposition::StillRunning => {
                    StatusCode::Internal(InternalCode::VmmFailed)
                }
                // Only reconciliation can settle what happened.
                Disposition::Applied | Disposition::Gone | Disposition::Indeterminate => {
                    StatusCode::Internal(InternalCode::Ambiguous)
                }
            },
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            DriverError::Failed { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of a driver call.
pub type Result<T, E = DriverError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
