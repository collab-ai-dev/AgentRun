// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeDiscoveryResponse {
    #[serde(rename = "members")]
    pub members: Vec<models::RangePeerMember>,
    #[serde(
        rename = "next_member_cursor",
        deserialize_with = "Option::deserialize"
    )]
    pub next_member_cursor: Option<String>,
    #[serde(rename = "interests")]
    pub interests: Vec<models::RangeDiscoveryCoverage>,
}

impl RangeDiscoveryResponse {
    pub fn new(
        members: Vec<models::RangePeerMember>,
        next_member_cursor: Option<String>,
        interests: Vec<models::RangeDiscoveryCoverage>,
    ) -> RangeDiscoveryResponse {
        RangeDiscoveryResponse {
            members,
            next_member_cursor,
            interests,
        }
    }
}
