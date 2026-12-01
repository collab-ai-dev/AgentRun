// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvacuationPage {
    #[serde(rename = "evacuations")]
    pub evacuations: Vec<models::Evacuation>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl EvacuationPage {
    pub fn new(evacuations: Vec<models::Evacuation>, next: Option<String>) -> EvacuationPage {
        EvacuationPage { evacuations, next }
    }
}
