// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWarmSpec {
    #[serde(rename = "key")]
    pub key: String,
    #[serde(rename = "frozen", skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    #[serde(rename = "network_open", skip_serializing_if = "Option::is_none")]
    pub network_open: Option<bool>,
}

impl NodeWarmSpec {
    pub fn new(key: String) -> NodeWarmSpec {
        NodeWarmSpec {
            key,
            frozen: None,
            network_open: None,
        }
    }
}
