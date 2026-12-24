// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnationList {
    #[serde(rename = "condemnations")]
    pub condemnations: Vec<models::Condemnation>,
    /// The released records of the origin that a condemnation recorded now would take, counted up to the most one takes.
    #[serde(rename = "released")]
    pub released: u64,
}

impl CondemnationList {
    pub fn new(condemnations: Vec<models::Condemnation>, released: u64) -> CondemnationList {
        CondemnationList {
            condemnations,
            released,
        }
    }
}
