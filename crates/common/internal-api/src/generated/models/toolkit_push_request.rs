// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitPushRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "pushed")]
    pub pushed: bool,
}

impl ToolkitPushRequest {
    pub fn new(tenant_id: String, pushed: bool) -> ToolkitPushRequest {
        ToolkitPushRequest { tenant_id, pushed }
    }
}
