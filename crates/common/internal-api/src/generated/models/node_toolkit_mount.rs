// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeToolkitMount {
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "path")]
    pub path: String,
    #[serde(rename = "mode")]
    pub mode: models::NodeToolkitMountMode,
    #[serde(rename = "index")]
    pub index: u32,
    /// The physical copy of the toolkit's image at the cell's durable origin (`objects/<digest>.<copy>`): a node that does not hold the image fetches it there before the start's admission.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}

impl NodeToolkitMount {
    pub fn new(
        toolkit: String,
        digest: String,
        size_bytes: u64,
        path: String,
        mode: models::NodeToolkitMountMode,
        index: u32,
    ) -> NodeToolkitMount {
        NodeToolkitMount {
            toolkit,
            digest,
            size_bytes,
            path,
            mode,
            index,
            copy: None,
        }
    }
}
