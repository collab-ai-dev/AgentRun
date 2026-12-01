// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePauseSealed {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "source_execution_id")]
    pub source_execution_id: agentrun_identity::Uuid,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "state")]
    pub state: State,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "artifact")]
    pub artifact: models::SealedArtifactDescriptor,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
}

impl NodePauseSealed {
    pub fn new(
        sandbox_id: String,
        source_execution_id: agentrun_identity::Uuid,
        tenancy: String,
        state: State,
        resume_mode: models::ResumeMode,
        artifact: models::SealedArtifactDescriptor,
        expires_at: i64,
    ) -> NodePauseSealed {
        NodePauseSealed {
            sandbox_id,
            source_execution_id,
            tenancy,
            state,
            resume_mode,
            artifact,
            expires_at,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum State {
    #[serde(rename = "paused_local_ready")]
    PausedLocalReady,
}

impl Default for State {
    fn default() -> State {
        Self::PausedLocalReady
    }
}
