// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreWarmProfileSet {
    #[serde(rename = "source")]
    pub source: models::WarmSource,
    #[serde(rename = "count")]
    pub count: u32,
    #[serde(rename = "frozen_count", skip_serializing_if = "Option::is_none")]
    pub frozen_count: Option<u32>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::NetworkInput>,
    #[serde(rename = "budget", deserialize_with = "Option::deserialize")]
    pub budget: Option<u64>,
}

impl StoreWarmProfileSet {
    pub fn new(source: models::WarmSource, count: u32, budget: Option<u64>) -> StoreWarmProfileSet {
        StoreWarmProfileSet {
            source,
            count,
            frozen_count: None,
            network: None,
            budget,
        }
    }
}
