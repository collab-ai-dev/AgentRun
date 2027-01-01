// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRecovery {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "source")]
    pub source: models::NodeInstanceKey,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "mode")]
    pub mode: models::HandoffExpiryMode,
    #[serde(rename = "expires_at_ms", deserialize_with = "Option::deserialize")]
    pub expires_at_ms: Option<i64>,
    #[serde(rename = "expiry_action", deserialize_with = "Option::deserialize")]
    pub expiry_action: Option<models::ExpiryAction>,
    #[serde(rename = "retry_attempts")]
    pub retry_attempts: i32,
    #[serde(rename = "retry_until_ms")]
    pub retry_until_ms: i64,
    #[serde(rename = "attempts")]
    pub attempts: Vec<models::HandoffAttempt>,
    #[serde(rename = "restore_plan")]
    pub restore_plan: models::HandoffRestorePlan,
    #[serde(rename = "anchor")]
    pub anchor: models::SandboxAnchor,
    #[serde(rename = "peers")]
    pub peers: models::PeerHeld,
}

impl HandoffRecovery {
    pub fn new(
        sandbox_id: String,
        migration_id: agentrun_identity::Uuid,
        source: models::NodeInstanceKey,
        artifact_id: String,
        manifest_digest: String,
        restore_format: models::RestoreFormat,
        mode: models::HandoffExpiryMode,
        expires_at_ms: Option<i64>,
        expiry_action: Option<models::ExpiryAction>,
        retry_attempts: i32,
        retry_until_ms: i64,
        attempts: Vec<models::HandoffAttempt>,
        restore_plan: models::HandoffRestorePlan,
        anchor: models::SandboxAnchor,
        peers: models::PeerHeld,
    ) -> HandoffRecovery {
        HandoffRecovery {
            sandbox_id,
            migration_id,
            source,
            artifact_id,
            manifest_digest,
            restore_format,
            mode,
            expires_at_ms,
            expiry_action,
            retry_attempts,
            retry_until_ms,
            attempts,
            restore_plan,
            anchor,
            peers,
        }
    }
}
