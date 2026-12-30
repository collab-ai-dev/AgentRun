// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersionRulesRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "rules")]
    pub rules: models::DiskVersionRules,
    /// The most bytes that the disks that keep versions and the space of their versions take together, by the tenant's policy; absent: the room of the node alone bounds them.
    #[serde(rename = "bound_bytes", skip_serializing_if = "Option::is_none")]
    pub bound_bytes: Option<u64>,
}

impl NodeDiskVersionRulesRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        rules: models::DiskVersionRules,
    ) -> NodeDiskVersionRulesRequest {
        NodeDiskVersionRulesRequest {
            mutation,
            rules,
            bound_bytes: None,
        }
    }
}
