// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// StoreTemplateWrite : The last write of a template's name. What was read of the name at a lower template generation than its mark may be of before the write.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateWrite {
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "mark")]
    pub mark: u64,
}

impl StoreTemplateWrite {
    /// The last write of a template's name. What was read of the name at a lower template generation than its mark may be of before the write.
    pub fn new(owner: String, name: String, mark: u64) -> StoreTemplateWrite {
        StoreTemplateWrite { owner, name, mark }
    }
}
