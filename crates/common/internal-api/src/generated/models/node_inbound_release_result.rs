// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInboundReleaseResult {
    #[serde(rename = "released")]
    pub released: bool,
}

impl NodeInboundReleaseResult {
    pub fn new(released: bool) -> NodeInboundReleaseResult {
        NodeInboundReleaseResult { released }
    }
}
