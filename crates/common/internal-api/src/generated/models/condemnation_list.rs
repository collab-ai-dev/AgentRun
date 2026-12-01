// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnationList {
    #[serde(rename = "condemnations")]
    pub condemnations: Vec<models::Condemnation>,
}

impl CondemnationList {
    pub fn new(condemnations: Vec<models::Condemnation>) -> CondemnationList {
        CondemnationList { condemnations }
    }
}
