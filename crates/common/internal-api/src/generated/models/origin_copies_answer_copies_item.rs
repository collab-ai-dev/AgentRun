// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginCopiesAnswerCopiesItem {
    #[serde(rename = "name")]
    pub name: String,
    /// The present copy's key suffix, or null for none
    #[serde(rename = "copy", deserialize_with = "Option::deserialize")]
    pub copy: Option<String>,
}

impl OriginCopiesAnswerCopiesItem {
    pub fn new(name: String, copy: Option<String>) -> OriginCopiesAnswerCopiesItem {
        OriginCopiesAnswerCopiesItem { name, copy }
    }
}
