// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmCreateRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "source")]
    pub source: models::WarmSource,
    #[serde(rename = "key")]
    pub key: String,
}

impl WarmCreateRequest {
    pub fn new(
        tenant_id: String,
        operation_id: agentrun_identity::Uuid,
        source: models::WarmSource,
        key: String,
    ) -> WarmCreateRequest {
        WarmCreateRequest {
            tenant_id,
            operation_id,
            source,
            key,
        }
    }
}
