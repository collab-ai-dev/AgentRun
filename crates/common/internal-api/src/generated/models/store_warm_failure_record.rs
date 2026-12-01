// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreWarmFailureRecord {
    #[serde(rename = "failure", deserialize_with = "Option::deserialize")]
    pub failure: Option<models::WarmFailure>,
}

impl StoreWarmFailureRecord {
    pub fn new(failure: Option<models::WarmFailure>) -> StoreWarmFailureRecord {
        StoreWarmFailureRecord { failure }
    }
}
