// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionExpiryRequest {
    #[serde(rename = "grace_secs")]
    pub grace_secs: u64,
    #[serde(rename = "limit")]
    pub limit: u32,
    #[serde(rename = "after", skip_serializing_if = "Option::is_none")]
    pub after: Option<models::DiskVersionExpiryPlace>,
}

impl DiskVersionExpiryRequest {
    pub fn new(grace_secs: u64, limit: u32) -> DiskVersionExpiryRequest {
        DiskVersionExpiryRequest {
            grace_secs,
            limit,
            after: None,
        }
    }
}
