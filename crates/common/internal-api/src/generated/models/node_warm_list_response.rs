// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWarmListResponse {
    #[serde(rename = "sandboxes")]
    pub sandboxes: Vec<models::NodeWarmListed>,
    #[serde(rename = "truncated")]
    pub truncated: bool,
}

impl NodeWarmListResponse {
    pub fn new(sandboxes: Vec<models::NodeWarmListed>, truncated: bool) -> NodeWarmListResponse {
        NodeWarmListResponse {
            sandboxes,
            truncated,
        }
    }
}
