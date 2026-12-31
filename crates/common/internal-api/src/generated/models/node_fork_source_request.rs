// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeForkSourceRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "fan_out")]
    pub fan_out: u32,
    #[serde(rename = "child_plan_digest")]
    pub child_plan_digest: String,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "hook_timeout_ms", skip_serializing_if = "Option::is_none")]
    pub hook_timeout_ms: Option<u32>,
    /// Unix milliseconds. Past it nobody waits for the capture: a node that did not begin it runs no hook and captures nothing.
    #[serde(rename = "not_after_ms", skip_serializing_if = "Option::is_none")]
    pub not_after_ms: Option<i64>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl NodeForkSourceRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        artifact_id: String,
        fan_out: u32,
        child_plan_digest: String,
    ) -> NodeForkSourceRequest {
        NodeForkSourceRequest {
            mutation,
            artifact_id,
            fan_out,
            child_plan_digest,
            memory_compression: None,
            hook_timeout_ms: None,
            not_after_ms: None,
            drop_page_cache: None,
        }
    }
}
