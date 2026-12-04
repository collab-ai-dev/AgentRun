// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitDistributionRequest {
    #[serde(rename = "pushed")]
    pub pushed: bool,
}

impl ToolkitDistributionRequest {
    pub fn new(pushed: bool) -> ToolkitDistributionRequest {
        ToolkitDistributionRequest { pushed }
    }
}
