// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarmProfile {
    #[serde(rename = "profile_id")]
    pub profile_id: String,
    #[serde(rename = "source")]
    pub source: models::WarmSource,
    #[serde(rename = "count")]
    pub count: u32,
    #[serde(rename = "frozen_count")]
    pub frozen_count: u32,
    #[serde(rename = "network", deserialize_with = "Option::deserialize")]
    pub network: Option<models::NetworkInput>,
    /// As the replica last heard.
    #[serde(rename = "ready")]
    pub ready: u64,
    #[serde(rename = "creating")]
    pub creating: u64,
    #[serde(rename = "frozen_ready")]
    pub frozen_ready: u64,
    #[serde(rename = "frozen_creating")]
    pub frozen_creating: u64,
    #[serde(rename = "last_failure", deserialize_with = "Option::deserialize")]
    pub last_failure: Option<models::WarmFailure>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
    #[serde(rename = "updated_at_ms")]
    pub updated_at_ms: u64,
}

impl WarmProfile {
    pub fn new(
        profile_id: String,
        source: models::WarmSource,
        count: u32,
        frozen_count: u32,
        network: Option<models::NetworkInput>,
        ready: u64,
        creating: u64,
        frozen_ready: u64,
        frozen_creating: u64,
        last_failure: Option<models::WarmFailure>,
        created_at_ms: u64,
        updated_at_ms: u64,
    ) -> WarmProfile {
        WarmProfile {
            profile_id,
            source,
            count,
            frozen_count,
            network,
            ready,
            creating,
            frozen_ready,
            frozen_creating,
            last_failure,
            created_at_ms,
            updated_at_ms,
        }
    }
}
