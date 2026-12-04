// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmStockKillResult {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "outcome")]
    pub outcome: models::WarmStockKillOutcome,
}

impl WarmStockKillResult {
    pub fn new(sandbox_id: String, outcome: models::WarmStockKillOutcome) -> WarmStockKillResult {
        WarmStockKillResult {
            sandbox_id,
            outcome,
        }
    }
}
