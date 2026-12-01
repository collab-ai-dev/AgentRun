// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeToolkitOwner {
    #[serde(rename = "uid")]
    pub uid: u64,
    #[serde(rename = "gid")]
    pub gid: u64,
}

impl NodeToolkitOwner {
    pub fn new(uid: u64, gid: u64) -> NodeToolkitOwner {
        NodeToolkitOwner { uid, gid }
    }
}
