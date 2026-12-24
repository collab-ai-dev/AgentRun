// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeToolkitBuild {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "state")]
    pub state: models::NodeToolkitBuildState,
    #[serde(rename = "digest", skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(rename = "size_bytes", skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(rename = "origin_id", skip_serializing_if = "Option::is_none")]
    pub origin_id: Option<String>,
    /// The key of the copy the build stored (`objects/<digest>.<copy>`), beside the origin that holds it.
    #[serde(rename = "origin", skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl NodeToolkitBuild {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        state: models::NodeToolkitBuildState,
    ) -> NodeToolkitBuild {
        NodeToolkitBuild {
            operation_id,
            state,
            digest: None,
            size_bytes: None,
            origin_id: None,
            origin: None,
            error: None,
        }
    }
}
