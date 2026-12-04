// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreWarmProfile {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "source")]
    pub source: models::WarmSource,
    #[serde(rename = "count")]
    pub count: u32,
    #[serde(rename = "frozen_count", skip_serializing_if = "Option::is_none")]
    pub frozen_count: Option<u32>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::NetworkInput>,
    #[serde(rename = "last_failure", deserialize_with = "Option::deserialize")]
    pub last_failure: Option<models::WarmFailure>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl StoreWarmProfile {
    pub fn new(
        tenant_id: String,
        id: String,
        source: models::WarmSource,
        count: u32,
        last_failure: Option<models::WarmFailure>,
        created_at: i64,
        updated_at: i64,
    ) -> StoreWarmProfile {
        StoreWarmProfile {
            tenant_id,
            id,
            source,
            count,
            frozen_count: None,
            network: None,
            last_failure,
            created_at,
            updated_at,
        }
    }
}
