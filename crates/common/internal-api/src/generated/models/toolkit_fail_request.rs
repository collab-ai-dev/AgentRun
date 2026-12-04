// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitFailRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "error")]
    pub error: String,
}

impl ToolkitFailRequest {
    pub fn new(operation_id: agentrun_identity::Uuid, error: String) -> ToolkitFailRequest {
        ToolkitFailRequest {
            operation_id,
            error,
        }
    }
}
