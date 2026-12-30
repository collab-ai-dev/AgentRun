// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersionTakeRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "take")]
    pub take: models::DiskVersionTake,
}

impl NodeDiskVersionTakeRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        take: models::DiskVersionTake,
    ) -> NodeDiskVersionTakeRequest {
        NodeDiskVersionTakeRequest { mutation, take }
    }
}
