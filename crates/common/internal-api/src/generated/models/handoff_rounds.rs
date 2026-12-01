// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRounds {
    #[serde(rename = "max_rounds")]
    pub max_rounds: u32,
    #[serde(rename = "residual_mib")]
    pub residual_mib: u32,
    #[serde(rename = "residual_ms")]
    pub residual_ms: u32,
    #[serde(rename = "budget_secs")]
    pub budget_secs: u32,
    #[serde(rename = "on_timeout")]
    pub on_timeout: models::HandoffOnTimeout,
}

impl HandoffRounds {
    pub fn new(
        max_rounds: u32,
        residual_mib: u32,
        residual_ms: u32,
        budget_secs: u32,
        on_timeout: models::HandoffOnTimeout,
    ) -> HandoffRounds {
        HandoffRounds {
            max_rounds,
            residual_mib,
            residual_ms,
            budget_secs,
            on_timeout,
        }
    }
}
