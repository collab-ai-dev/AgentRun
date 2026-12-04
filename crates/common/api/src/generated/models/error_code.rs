// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// ErrorCode : The closed public error code. Each code has one HTTP status and one retryability, except where its row names two.
/// The closed public error code. Each code has one HTTP status and one retryability, except where its row names two.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ErrorCode {
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    #[serde(rename = "unsupported_combination")]
    UnsupportedCombination,
    #[serde(rename = "unauthenticated")]
    Unauthenticated,
    #[serde(rename = "forbidden")]
    Forbidden,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "lifecycle_conflict")]
    LifecycleConflict,
    #[serde(rename = "idempotency_conflict")]
    IdempotencyConflict,
    #[serde(rename = "operation_superseded")]
    OperationSuperseded,
    #[serde(rename = "explicit_resume_required")]
    ExplicitResumeRequired,
    #[serde(rename = "revision_gap")]
    RevisionGap,
    #[serde(rename = "snapshot_not_ready")]
    SnapshotNotReady,
    #[serde(rename = "not_capturable")]
    NotCapturable,
    #[serde(rename = "gone")]
    Gone,
    #[serde(rename = "sandbox_not_ready")]
    SandboxNotReady,
    #[serde(rename = "quota_exceeded")]
    QuotaExceeded,
    #[serde(rename = "rate_limited")]
    RateLimited,
    #[serde(rename = "capacity_unavailable")]
    CapacityUnavailable,
    #[serde(rename = "owner_unavailable")]
    OwnerUnavailable,
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "artifact_unavailable")]
    ArtifactUnavailable,
    #[serde(rename = "snapshot_not_restorable")]
    SnapshotNotRestorable,
    #[serde(rename = "publication_failed")]
    PublicationFailed,
    #[serde(rename = "create_outcome_ambiguous")]
    CreateOutcomeAmbiguous,
    #[serde(rename = "operation_outcome_ambiguous")]
    OperationOutcomeAmbiguous,
    #[serde(rename = "internal")]
    Internal,
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::InvalidRequest => write!(f, "invalid_request"),
            Self::UnsupportedCombination => write!(f, "unsupported_combination"),
            Self::Unauthenticated => write!(f, "unauthenticated"),
            Self::Forbidden => write!(f, "forbidden"),
            Self::NotFound => write!(f, "not_found"),
            Self::LifecycleConflict => write!(f, "lifecycle_conflict"),
            Self::IdempotencyConflict => write!(f, "idempotency_conflict"),
            Self::OperationSuperseded => write!(f, "operation_superseded"),
            Self::ExplicitResumeRequired => write!(f, "explicit_resume_required"),
            Self::RevisionGap => write!(f, "revision_gap"),
            Self::SnapshotNotReady => write!(f, "snapshot_not_ready"),
            Self::NotCapturable => write!(f, "not_capturable"),
            Self::Gone => write!(f, "gone"),
            Self::SandboxNotReady => write!(f, "sandbox_not_ready"),
            Self::QuotaExceeded => write!(f, "quota_exceeded"),
            Self::RateLimited => write!(f, "rate_limited"),
            Self::CapacityUnavailable => write!(f, "capacity_unavailable"),
            Self::OwnerUnavailable => write!(f, "owner_unavailable"),
            Self::Restoring => write!(f, "restoring"),
            Self::ArtifactUnavailable => write!(f, "artifact_unavailable"),
            Self::SnapshotNotRestorable => write!(f, "snapshot_not_restorable"),
            Self::PublicationFailed => write!(f, "publication_failed"),
            Self::CreateOutcomeAmbiguous => write!(f, "create_outcome_ambiguous"),
            Self::OperationOutcomeAmbiguous => write!(f, "operation_outcome_ambiguous"),
            Self::Internal => write!(f, "internal"),
        }
    }
}

impl Default for ErrorCode {
    fn default() -> ErrorCode {
        Self::InvalidRequest
    }
}
