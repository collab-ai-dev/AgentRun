// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWarmKillRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
}

impl NodeWarmKillRequest {
    pub fn new(tenant_id: String, sandbox_id: String) -> NodeWarmKillRequest {
        NodeWarmKillRequest {
            tenant_id,
            sandbox_id,
        }
    }
}
