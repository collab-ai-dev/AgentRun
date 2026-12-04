// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitReadyRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "origin")]
    pub origin: String,
}

impl ToolkitReadyRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        digest: String,
        size_bytes: u64,
        origin: String,
    ) -> ToolkitReadyRequest {
        ToolkitReadyRequest {
            operation_id,
            digest,
            size_bytes,
            origin,
        }
    }
}
