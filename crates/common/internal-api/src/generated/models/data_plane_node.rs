// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataPlaneNode {
    #[serde(rename = "node_tag")]
    pub node_tag: String,
    #[serde(rename = "data_plane_address")]
    pub data_plane_address: String,
}

impl DataPlaneNode {
    pub fn new(node_tag: String, data_plane_address: String) -> DataPlaneNode {
        DataPlaneNode {
            node_tag,
            data_plane_address,
        }
    }
}
