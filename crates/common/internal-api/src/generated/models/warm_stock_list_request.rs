// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmStockListRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "key")]
    pub key: String,
}

impl WarmStockListRequest {
    pub fn new(tenant_id: String, key: String) -> WarmStockListRequest {
        WarmStockListRequest { tenant_id, key }
    }
}
