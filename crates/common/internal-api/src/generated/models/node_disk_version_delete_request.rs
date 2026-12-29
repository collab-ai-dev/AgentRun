// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersionDeleteRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
}

impl NodeDiskVersionDeleteRequest {
    pub fn new(mutation: models::NodeMutationRequest) -> NodeDiskVersionDeleteRequest {
        NodeDiskVersionDeleteRequest { mutation }
    }
}
