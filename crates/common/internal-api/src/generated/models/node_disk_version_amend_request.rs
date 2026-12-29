// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersionAmendRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "amend")]
    pub amend: models::DiskVersionAmend,
}

impl NodeDiskVersionAmendRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        amend: models::DiskVersionAmend,
    ) -> NodeDiskVersionAmendRequest {
        NodeDiskVersionAmendRequest { mutation, amend }
    }
}
