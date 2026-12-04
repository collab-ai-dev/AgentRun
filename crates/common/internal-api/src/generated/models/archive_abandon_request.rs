// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveAbandonRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "archive_attempt_id")]
    pub archive_attempt_id: agentrun_identity::Uuid,
    #[serde(rename = "commit_not_after")]
    pub commit_not_after: i64,
}

impl ArchiveAbandonRequest {
    pub fn new(
        sandbox_id: String,
        artifact_id: String,
        tenancy: String,
        archive_attempt_id: agentrun_identity::Uuid,
        commit_not_after: i64,
    ) -> ArchiveAbandonRequest {
        ArchiveAbandonRequest {
            sandbox_id,
            artifact_id,
            tenancy,
            archive_attempt_id,
            commit_not_after,
        }
    }
}
