// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRecoveryPage {
    #[serde(rename = "recoveries")]
    pub recoveries: Vec<models::HandoffRecovery>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl HandoffRecoveryPage {
    pub fn new(
        recoveries: Vec<models::HandoffRecovery>,
        next: Option<String>,
    ) -> HandoffRecoveryPage {
        HandoffRecoveryPage { recoveries, next }
    }
}
