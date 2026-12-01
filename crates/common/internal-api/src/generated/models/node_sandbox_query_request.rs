// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxQueryRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "cursor", deserialize_with = "Option::deserialize")]
    pub cursor: Option<String>,
    #[serde(rename = "limit")]
    pub limit: u32,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "states", skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<models::NodeSandboxLifecycle>>,
}

impl NodeSandboxQueryRequest {
    pub fn new(tenant_id: String, cursor: Option<String>, limit: u32) -> NodeSandboxQueryRequest {
        NodeSandboxQueryRequest {
            tenant_id,
            cursor,
            limit,
            labels: None,
            states: None,
        }
    }
}
