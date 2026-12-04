// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePeerEndpoint {
    #[serde(rename = "endpoint_id")]
    pub endpoint_id: String,
    #[serde(rename = "direct_addresses")]
    pub direct_addresses: Vec<String>,
}

impl NodePeerEndpoint {
    pub fn new(endpoint_id: String, direct_addresses: Vec<String>) -> NodePeerEndpoint {
        NodePeerEndpoint {
            endpoint_id,
            direct_addresses,
        }
    }
}
