// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeResourceCatalog {
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "descriptors")]
    pub descriptors: Vec<String>,
}

impl NodeResourceCatalog {
    pub fn new(revision: u64, descriptors: Vec<String>) -> NodeResourceCatalog {
        NodeResourceCatalog {
            revision,
            descriptors,
        }
    }
}
