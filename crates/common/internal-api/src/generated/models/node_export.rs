// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeExport {
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "index")]
    pub index: u32,
}

impl NodeExport {
    pub fn new(
        toolkit: String,
        name: String,
        digest: String,
        size_bytes: u64,
        index: u32,
    ) -> NodeExport {
        NodeExport {
            toolkit,
            name,
            digest,
            size_bytes,
            index,
        }
    }
}
