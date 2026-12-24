// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingRestore {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "source")]
    pub source: models::NodeInstanceKey,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
    #[serde(rename = "assigned_at")]
    pub assigned_at: i64,
    #[serde(rename = "resume_wanted", skip_serializing_if = "Option::is_none")]
    pub resume_wanted: Option<bool>,
}

impl PendingRestore {
    pub fn new(
        artifact_id: String,
        manifest_digest: String,
        source: models::NodeInstanceKey,
        resume_mode: models::ResumeMode,
        operation_id: agentrun_identity::Uuid,
        lease_until: i64,
        assigned_at: i64,
    ) -> PendingRestore {
        PendingRestore {
            artifact_id,
            manifest_digest,
            source,
            resume_mode,
            operation_id,
            lease_until,
            assigned_at,
            resume_wanted: None,
        }
    }
}
