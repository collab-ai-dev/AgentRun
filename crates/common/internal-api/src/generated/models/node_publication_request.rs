// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePublicationRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "fence")]
    pub fence: u64,
    /// Objects of the published artifact whose copy the store refused as condemned; the node stores a new copy of each and publishes the artifact again.
    #[serde(rename = "stale", skip_serializing_if = "Option::is_none")]
    pub stale: Option<Vec<String>>,
    /// The store holds the artifact as ready. A published job ends; what the node still keeps of it is a cache, given up under disk pressure or with the job's row. A node that has no such job answers 404.
    #[serde(rename = "ready", skip_serializing_if = "Option::is_none")]
    pub ready: Option<bool>,
}

impl NodePublicationRequest {
    pub fn new(operation_id: agentrun_identity::Uuid, fence: u64) -> NodePublicationRequest {
        NodePublicationRequest {
            operation_id,
            fence,
            stale: None,
            ready: None,
        }
    }
}
