// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeToolkitBuildRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "source")]
    pub source: models::NodeToolkitSource,
    #[serde(rename = "format")]
    pub format: models::NodeToolkitFormat,
    #[serde(rename = "extract")]
    pub extract: bool,
    #[serde(rename = "owner")]
    pub owner: models::NodeToolkitOwner,
    #[serde(rename = "max_image_bytes")]
    pub max_image_bytes: u64,
    #[serde(rename = "deadline_ms")]
    pub deadline_ms: u64,
    #[serde(rename = "allowed_hosts")]
    pub allowed_hosts: Vec<String>,
}

impl NodeToolkitBuildRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        toolkit: String,
        tenant_id: String,
        source: models::NodeToolkitSource,
        format: models::NodeToolkitFormat,
        extract: bool,
        owner: models::NodeToolkitOwner,
        max_image_bytes: u64,
        deadline_ms: u64,
        allowed_hosts: Vec<String>,
    ) -> NodeToolkitBuildRequest {
        NodeToolkitBuildRequest {
            operation_id,
            toolkit,
            tenant_id,
            source,
            format,
            extract,
            owner,
            max_image_bytes,
            deadline_ms,
            allowed_hosts,
        }
    }
}
