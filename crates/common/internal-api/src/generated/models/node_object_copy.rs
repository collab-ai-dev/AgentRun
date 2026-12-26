// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeObjectCopy {
    #[serde(rename = "name")]
    pub name: String,
    /// One upload of an object: the suffix of its key on the origin.
    #[serde(rename = "copy")]
    pub copy: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
}

impl NodeObjectCopy {
    pub fn new(name: String, copy: String, size_bytes: u64) -> NodeObjectCopy {
        NodeObjectCopy {
            name,
            copy,
            size_bytes,
        }
    }
}
