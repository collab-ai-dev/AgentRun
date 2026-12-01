// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorStates {
    #[serde(rename = "archived")]
    pub archived: Vec<String>,
    #[serde(rename = "ended")]
    pub ended: Vec<String>,
}

impl AnchorStates {
    pub fn new(archived: Vec<String>, ended: Vec<String>) -> AnchorStates {
        AnchorStates { archived, ended }
    }
}
