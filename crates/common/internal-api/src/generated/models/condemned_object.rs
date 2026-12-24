// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// CondemnedObject : An object and the physical copies of it that a listing took. A delete takes no other copy.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnedObject {
    #[serde(rename = "key")]
    pub key: String,
    #[serde(rename = "copies")]
    pub copies: Vec<String>,
}

impl CondemnedObject {
    /// An object and the physical copies of it that a listing took. A delete takes no other copy.
    pub fn new(key: String, copies: Vec<String>) -> CondemnedObject {
        CondemnedObject { key, copies }
    }
}
