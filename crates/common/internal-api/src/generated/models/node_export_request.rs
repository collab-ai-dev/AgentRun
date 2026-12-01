// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeExportRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
}

impl NodeExportRequest {
    pub fn new(
        tenant_id: String,
        toolkit: String,
        name: String,
        digest: String,
        size_bytes: u64,
    ) -> NodeExportRequest {
        NodeExportRequest {
            tenant_id,
            toolkit,
            name,
            digest,
            size_bytes,
        }
    }
}
