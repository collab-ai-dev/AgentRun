// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitOwner {
    #[serde(rename = "uid")]
    pub uid: u64,
    #[serde(rename = "gid")]
    pub gid: u64,
}

impl ToolkitOwner {
    pub fn new(uid: u64, gid: u64) -> ToolkitOwner {
        ToolkitOwner { uid, gid }
    }
}
