// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMutationRequest {
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_digest")]
    pub operation_digest: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
}

impl NodeMutationRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        operation_id: agentrun_identity::Uuid,
        operation_digest: String,
        tenant_id: String,
    ) -> NodeMutationRequest {
        NodeMutationRequest {
            request_id,
            operation_id,
            operation_digest,
            tenant_id,
        }
    }
}
