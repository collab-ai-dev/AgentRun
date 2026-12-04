// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginCopiesRequest {
    #[serde(rename = "names")]
    pub names: Vec<String>,
}

impl OriginCopiesRequest {
    pub fn new(names: Vec<String>) -> OriginCopiesRequest {
        OriginCopiesRequest { names }
    }
}
