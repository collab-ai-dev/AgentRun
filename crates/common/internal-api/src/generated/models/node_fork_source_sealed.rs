// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeForkSourceSealed {
    #[serde(
        rename = "network_policy_content",
        skip_serializing_if = "Option::is_none"
    )]
    pub network_policy_content: Option<models::NetworkPolicyDocument>,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "continuation")]
    pub continuation: models::ParentContinuation,
    #[serde(rename = "artifact")]
    pub artifact: models::SealedArtifactDescriptor,
}

impl NodeForkSourceSealed {
    pub fn new(
        sandbox_id: String,
        execution_id: agentrun_identity::Uuid,
        continuation: models::ParentContinuation,
        artifact: models::SealedArtifactDescriptor,
    ) -> NodeForkSourceSealed {
        NodeForkSourceSealed {
            network_policy_content: None,
            sandbox_id,
            execution_id,
            continuation,
            artifact,
        }
    }
}
