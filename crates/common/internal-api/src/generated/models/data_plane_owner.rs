// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataPlaneOwner {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "data_plane_address")]
    pub data_plane_address: String,
}

impl DataPlaneOwner {
    pub fn new(sandbox_id: String, data_plane_address: String) -> DataPlaneOwner {
        DataPlaneOwner {
            sandbox_id,
            data_plane_address,
        }
    }
}
