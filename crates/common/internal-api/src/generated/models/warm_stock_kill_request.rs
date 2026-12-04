// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmStockKillRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "sandbox_ids")]
    pub sandbox_ids: Vec<String>,
}

impl WarmStockKillRequest {
    pub fn new(tenant_id: String, sandbox_ids: Vec<String>) -> WarmStockKillRequest {
        WarmStockKillRequest {
            tenant_id,
            sandbox_ids,
        }
    }
}
