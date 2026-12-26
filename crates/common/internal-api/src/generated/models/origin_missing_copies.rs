// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginMissingCopies {
    #[serde(rename = "keys")]
    pub keys: Vec<String>,
}

impl OriginMissingCopies {
    pub fn new(keys: Vec<String>) -> OriginMissingCopies {
        OriginMissingCopies { keys }
    }
}
