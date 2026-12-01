// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorStateQuery {
    #[serde(rename = "sandbox_ids")]
    pub sandbox_ids: Vec<String>,
}

impl AnchorStateQuery {
    pub fn new(sandbox_ids: Vec<String>) -> AnchorStateQuery {
        AnchorStateQuery { sandbox_ids }
    }
}
