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
    /// The physical copy of the toolkit's image at the cell's durable origin (`objects/<digest>.<copy>`): an owner that does not hold the image fetches it there before it adds the entry.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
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
            copy: None,
        }
    }
}
