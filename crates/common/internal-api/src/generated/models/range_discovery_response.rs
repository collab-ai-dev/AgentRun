// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeDiscoveryResponse {
    /// What names the cell's members. Every API server that holds the same members names them alike.
    #[serde(rename = "members_generation")]
    pub members_generation: String,
    /// Until when the members of this generation hold, those of an earlier answer as well.
    #[serde(rename = "members_expire_at_unix_seconds")]
    pub members_expire_at_unix_seconds: u64,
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
        members_generation: String,
        members_expire_at_unix_seconds: u64,
        members: Vec<models::RangePeerMember>,
        next_member_cursor: Option<String>,
        interests: Vec<models::RangeDiscoveryCoverage>,
    ) -> RangeDiscoveryResponse {
        RangeDiscoveryResponse {
            members_generation,
            members_expire_at_unix_seconds,
            members,
            next_member_cursor,
            interests,
        }
    }
}
