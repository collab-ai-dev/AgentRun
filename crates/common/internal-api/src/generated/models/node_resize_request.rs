// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeResizeRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "budget_ms")]
    pub budget_ms: u64,
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
}

impl NodeResizeRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        budget_ms: u64,
        limits: models::SandboxLimits,
    ) -> NodeResizeRequest {
        NodeResizeRequest {
            mutation,
            budget_ms,
            vcpus: None,
            mem_mib: None,
            limits,
        }
    }
}
