// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeSandboxPatchRequest : labels replaces every label. lifecycle holds the members that change, which the node lays over the row's under its lock; a member that is absent stays as it is.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxPatchRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "lifecycle", skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<models::LifecyclePolicy>,
}

impl NodeSandboxPatchRequest {
    /// labels replaces every label. lifecycle holds the members that change, which the node lays over the row's under its lock; a member that is absent stays as it is.
    pub fn new(mutation: models::NodeMutationRequest) -> NodeSandboxPatchRequest {
        NodeSandboxPatchRequest {
            mutation,
            labels: None,
            lifecycle: None,
        }
    }
}
