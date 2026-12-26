// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginCopyPage {
    #[serde(rename = "keys")]
    pub keys: Vec<String>,
    /// The key the next page starts after; none at the end
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl OriginCopyPage {
    pub fn new(keys: Vec<String>, next: Option<String>) -> OriginCopyPage {
        OriginCopyPage { keys, next }
    }
}
