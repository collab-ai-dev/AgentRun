// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorReplica {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "round")]
    pub round: u64,
    #[serde(rename = "committed_at")]
    pub committed_at: i64,
}

impl AnchorReplica {
    pub fn new(
        artifact_id: String,
        manifest_digest: String,
        resume_mode: models::ResumeMode,
        round: u64,
        committed_at: i64,
    ) -> AnchorReplica {
        AnchorReplica {
            artifact_id,
            manifest_digest,
            resume_mode,
            round,
            committed_at,
        }
    }
}
