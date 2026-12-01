// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxPatchRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(
        rename = "effective_lifecycle",
        skip_serializing_if = "Option::is_none"
    )]
    pub effective_lifecycle: Option<models::LifecyclePolicy>,
}

impl NodeSandboxPatchRequest {
    pub fn new(mutation: models::NodeMutationRequest) -> NodeSandboxPatchRequest {
        NodeSandboxPatchRequest {
            mutation,
            labels: None,
            effective_lifecycle: None,
        }
    }
}
