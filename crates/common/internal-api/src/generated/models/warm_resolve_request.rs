// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmResolveRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "source")]
    pub source: models::WarmSource,
}

impl WarmResolveRequest {
    pub fn new(tenant_id: String, source: models::WarmSource) -> WarmResolveRequest {
        WarmResolveRequest { tenant_id, source }
    }
}
