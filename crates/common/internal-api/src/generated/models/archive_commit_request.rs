// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveCommitRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "operation_id", deserialize_with = "Option::deserialize")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "archive_attempt_id")]
    pub archive_attempt_id: agentrun_identity::Uuid,
    #[serde(rename = "commit_not_after")]
    pub commit_not_after: i64,
    #[serde(
        rename = "network_policy_content",
        skip_serializing_if = "Option::is_none"
    )]
    pub network_policy_content: Option<models::NetworkPolicyDocument>,
    #[serde(rename = "artifact")]
    pub artifact: models::ArchiveArtifact,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "restore_spec")]
    pub restore_spec: models::SandboxRestoreSpec,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
}

impl ArchiveCommitRequest {
    pub fn new(
        sandbox_id: String,
        operation_id: Option<agentrun_identity::Uuid>,
        tenancy: String,
        archive_attempt_id: agentrun_identity::Uuid,
        commit_not_after: i64,
        artifact: models::ArchiveArtifact,
        resume_mode: models::ResumeMode,
        restore_spec: models::SandboxRestoreSpec,
        expires_at: i64,
    ) -> ArchiveCommitRequest {
        ArchiveCommitRequest {
            sandbox_id,
            operation_id,
            tenancy,
            archive_attempt_id,
            commit_not_after,
            network_policy_content: None,
            artifact,
            resume_mode,
            restore_spec,
            expires_at,
        }
    }
}
