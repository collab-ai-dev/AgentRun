// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactHoldRequest {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "held")]
    pub held: models::HeldArtifactDescriptor,
    #[serde(rename = "deadline_at")]
    pub deadline_at: u64,
}

impl NodeArtifactHoldRequest {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        sandbox_id: String,
        tenancy: String,
        held: models::HeldArtifactDescriptor,
        deadline_at: u64,
    ) -> NodeArtifactHoldRequest {
        NodeArtifactHoldRequest {
            migration_id,
            sandbox_id,
            tenancy,
            held,
            deadline_at,
        }
    }
}
