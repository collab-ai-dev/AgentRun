// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCancelCreateRequest {
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
}

impl NodeCancelCreateRequest {
    pub fn new(instance_uid: agentrun_identity::Uuid) -> NodeCancelCreateRequest {
        NodeCancelCreateRequest { instance_uid }
    }
}
