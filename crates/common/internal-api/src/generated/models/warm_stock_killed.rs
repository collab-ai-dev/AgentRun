// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmStockKilled {
    #[serde(rename = "results")]
    pub results: Vec<models::WarmStockKillResult>,
}

impl WarmStockKilled {
    pub fn new(results: Vec<models::WarmStockKillResult>) -> WarmStockKilled {
        WarmStockKilled { results }
    }
}
