// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplicaCommitRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "round")]
    pub round: u64,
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

impl ReplicaCommitRequest {
    pub fn new(
        sandbox_id: String,
        tenancy: String,
        round: u64,
        artifact: models::ArchiveArtifact,
        resume_mode: models::ResumeMode,
        restore_spec: models::SandboxRestoreSpec,
        expires_at: i64,
    ) -> ReplicaCommitRequest {
        ReplicaCommitRequest {
            sandbox_id,
            tenancy,
            round,
            network_policy_content: None,
            artifact,
            resume_mode,
            restore_spec,
            expires_at,
        }
    }
}
