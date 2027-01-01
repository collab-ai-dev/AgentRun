// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum InternalErrorCode {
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
    #[serde(rename = "not_capturable")]
    NotCapturable,
    #[serde(rename = "node_registration_required")]
    NodeRegistrationRequired,
    #[serde(rename = "idempotency_conflict")]
    IdempotencyConflict,
    #[serde(rename = "operation_superseded")]
    OperationSuperseded,
    #[serde(rename = "anchor_superseded")]
    AnchorSuperseded,
    #[serde(rename = "auth_epoch_conflict")]
    AuthEpochConflict,
    #[serde(rename = "explicit_resume_required")]
    ExplicitResumeRequired,
    #[serde(rename = "gone")]
    Gone,
    #[serde(rename = "quota_exceeded")]
    QuotaExceeded,
    #[serde(rename = "capacity_unavailable")]
    CapacityUnavailable,
    #[serde(rename = "owner_unavailable")]
    OwnerUnavailable,
    #[serde(rename = "create_outcome_ambiguous")]
    CreateOutcomeAmbiguous,
    #[serde(rename = "operation_outcome_ambiguous")]
    OperationOutcomeAmbiguous,
    #[serde(rename = "artifact_unavailable")]
    ArtifactUnavailable,
    #[serde(rename = "publication_failed")]
    PublicationFailed,
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "revision_gap")]
    RevisionGap,
    #[serde(rename = "node_tag_conflict")]
    NodeTagConflict,
    #[serde(rename = "node_tag_taken")]
    NodeTagTaken,
    #[serde(rename = "not_here")]
    NotHere,
    #[serde(rename = "attempt_cancelled")]
    AttemptCancelled,
    #[serde(rename = "attempt_expired")]
    AttemptExpired,
    #[serde(rename = "sandbox_not_ready")]
    SandboxNotReady,
    #[serde(rename = "snapshot_not_ready")]
    SnapshotNotReady,
    #[serde(rename = "snapshot_not_restorable")]
    SnapshotNotRestorable,
    #[serde(rename = "no_warm")]
    NoWarm,
    #[serde(rename = "stock_held")]
    StockHeld,
    #[serde(rename = "warm_ceiling")]
    WarmCeiling,
    #[serde(rename = "warm_not_ready")]
    WarmNotReady,
    #[serde(rename = "internal")]
    Internal,
}

impl std::fmt::Display for InternalErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::InvalidRequest => write!(f, "invalid_request"),
            Self::UnsupportedCombination => write!(f, "unsupported_combination"),
            Self::Unauthenticated => write!(f, "unauthenticated"),
            Self::Forbidden => write!(f, "forbidden"),
            Self::NotFound => write!(f, "not_found"),
            Self::LifecycleConflict => write!(f, "lifecycle_conflict"),
            Self::NotCapturable => write!(f, "not_capturable"),
            Self::NodeRegistrationRequired => write!(f, "node_registration_required"),
            Self::IdempotencyConflict => write!(f, "idempotency_conflict"),
            Self::OperationSuperseded => write!(f, "operation_superseded"),
            Self::AnchorSuperseded => write!(f, "anchor_superseded"),
            Self::AuthEpochConflict => write!(f, "auth_epoch_conflict"),
            Self::ExplicitResumeRequired => write!(f, "explicit_resume_required"),
            Self::Gone => write!(f, "gone"),
            Self::QuotaExceeded => write!(f, "quota_exceeded"),
            Self::CapacityUnavailable => write!(f, "capacity_unavailable"),
            Self::OwnerUnavailable => write!(f, "owner_unavailable"),
            Self::CreateOutcomeAmbiguous => write!(f, "create_outcome_ambiguous"),
            Self::OperationOutcomeAmbiguous => write!(f, "operation_outcome_ambiguous"),
            Self::ArtifactUnavailable => write!(f, "artifact_unavailable"),
            Self::PublicationFailed => write!(f, "publication_failed"),
            Self::Restoring => write!(f, "restoring"),
            Self::RevisionGap => write!(f, "revision_gap"),
            Self::NodeTagConflict => write!(f, "node_tag_conflict"),
            Self::NodeTagTaken => write!(f, "node_tag_taken"),
            Self::NotHere => write!(f, "not_here"),
            Self::AttemptCancelled => write!(f, "attempt_cancelled"),
            Self::AttemptExpired => write!(f, "attempt_expired"),
            Self::SandboxNotReady => write!(f, "sandbox_not_ready"),
            Self::SnapshotNotReady => write!(f, "snapshot_not_ready"),
            Self::SnapshotNotRestorable => write!(f, "snapshot_not_restorable"),
            Self::NoWarm => write!(f, "no_warm"),
            Self::StockHeld => write!(f, "stock_held"),
            Self::WarmCeiling => write!(f, "warm_ceiling"),
            Self::WarmNotReady => write!(f, "warm_not_ready"),
            Self::Internal => write!(f, "internal"),
        }
    }
}

impl Default for InternalErrorCode {
    fn default() -> InternalErrorCode {
        Self::InvalidRequest
    }
}
