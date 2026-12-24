// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateProofs {
    /// Objects the registration must be shown to hold.
    #[serde(rename = "objects")]
    pub objects: Vec<String>,
}

impl StoreTemplateProofs {
    pub fn new(objects: Vec<String>) -> StoreTemplateProofs {
        StoreTemplateProofs { objects }
    }
}
