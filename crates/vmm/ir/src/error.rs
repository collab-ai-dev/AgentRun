//! The errors of this crate.

use std::any::Any;

use agentrun_artifact_format::FormatError;
use agentrun_domain::DomainError;
use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum VmmIrError {
    #[snafu(display("owner claim version {version} is not supported"))]
    ClaimVersion {
        version: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the owner claim's {field} is malformed"))]
    ClaimField {
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the owner claim's signature does not verify"))]
    ClaimSignature {
        #[snafu(implicit)]
        location: Location,
    },

    /// A value of the VM description breaks a field rule.
    #[snafu(display("invalid {what}: {reason}"))]
    Invalid {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// Valid values that cannot go together in one VM.
    #[snafu(display("unsupported {what}: {reason}"))]
    Unsupported {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A shared vocabulary value (boot shape, size) refuses.
    #[snafu(display("invalid {what}"))]
    Domain {
        what: &'static str,
        source: DomainError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A portable format value (direct subtrees, a restore format) refuses.
    #[snafu(display("invalid {what}"))]
    Format {
        what: &'static str,
        source: FormatError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for VmmIrError {
    fn status_code(&self) -> StatusCode {
        match self {
            // A claim that does not verify names no owner: the node quarantines the process and
            // the failure is a defect or tampering, never a retry.
            VmmIrError::ClaimVersion { .. }
            | VmmIrError::ClaimField { .. }
            | VmmIrError::ClaimSignature { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            VmmIrError::Invalid { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            VmmIrError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            VmmIrError::Domain { source, .. } => source.status_code(),
            VmmIrError::Format { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = VmmIrError> = std::result::Result<T, E>;

/// Refuses a value that breaks a field rule.
pub(crate) fn invalid<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    InvalidSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

/// Refuses values that cannot go together.
pub(crate) fn unsupported<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    UnsupportedSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}
