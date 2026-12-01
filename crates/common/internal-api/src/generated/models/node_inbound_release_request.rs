// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInboundReleaseRequest {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
}

impl NodeInboundReleaseRequest {
    pub fn new(migration_id: agentrun_identity::Uuid) -> NodeInboundReleaseRequest {
        NodeInboundReleaseRequest { migration_id }
    }
}
