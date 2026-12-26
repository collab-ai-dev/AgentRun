// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCondemnation {
    #[serde(rename = "mode")]
    pub mode: models::CondemnationMode,
    #[serde(rename = "candidates")]
    pub candidates: Vec<models::CondemnedObject>,
}

impl NodeCondemnation {
    pub fn new(
        mode: models::CondemnationMode,
        candidates: Vec<models::CondemnedObject>,
    ) -> NodeCondemnation {
        NodeCondemnation { mode, candidates }
    }
}
