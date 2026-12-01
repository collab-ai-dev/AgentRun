// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeDiscoveryRequest {
    #[serde(rename = "consumer_endpoint")]
    pub consumer_endpoint: String,
    #[serde(rename = "member_cursor", deserialize_with = "Option::deserialize")]
    pub member_cursor: Option<String>,
    #[serde(rename = "interests")]
    pub interests: Vec<models::RangeDiscoveryInterest>,
}

impl RangeDiscoveryRequest {
    pub fn new(
        consumer_endpoint: String,
        member_cursor: Option<String>,
        interests: Vec<models::RangeDiscoveryInterest>,
    ) -> RangeDiscoveryRequest {
        RangeDiscoveryRequest {
            consumer_endpoint,
            member_cursor,
            interests,
        }
    }
}
