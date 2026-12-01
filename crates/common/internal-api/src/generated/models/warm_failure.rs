// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmFailure {
    #[serde(rename = "reason")]
    pub reason: Reason,
    #[serde(rename = "message")]
    pub message: String,
    #[serde(rename = "at")]
    pub at: i64,
}

impl WarmFailure {
    pub fn new(reason: Reason, message: String, at: i64) -> WarmFailure {
        WarmFailure {
            reason,
            message,
            at,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Reason {
    #[serde(rename = "snapshot_not_ready")]
    SnapshotNotReady,
    #[serde(rename = "snapshot_not_restorable")]
    SnapshotNotRestorable,
    #[serde(rename = "quota_exhausted")]
    QuotaExhausted,
    #[serde(rename = "capacity_unavailable")]
    CapacityUnavailable,
    #[serde(rename = "template_unavailable")]
    TemplateUnavailable,
    #[serde(rename = "not_ready")]
    NotReady,
    #[serde(rename = "create_failed")]
    CreateFailed,
}

impl Default for Reason {
    fn default() -> Reason {
        Self::SnapshotNotReady
    }
}
