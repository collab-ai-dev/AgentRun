// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitReadyRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    /// Who holds the operation's lease
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "lease_fence")]
    pub lease_fence: u64,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    /// The key of the copy the build stored (`objects/<digest>.<copy>`).
    #[serde(rename = "origin")]
    pub origin: String,
}

impl ToolkitReadyRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        holder: String,
        lease_fence: u64,
        digest: String,
        size_bytes: u64,
        origin_id: String,
        origin: String,
    ) -> ToolkitReadyRequest {
        ToolkitReadyRequest {
            operation_id,
            holder,
            lease_fence,
            digest,
            size_bytes,
            origin_id,
            origin,
        }
    }
}
