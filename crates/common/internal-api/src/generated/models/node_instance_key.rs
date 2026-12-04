// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInstanceKey {
    #[serde(rename = "node_id")]
    pub node_id: String,
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
}

impl NodeInstanceKey {
    pub fn new(node_id: String, instance_uid: agentrun_identity::Uuid) -> NodeInstanceKey {
        NodeInstanceKey {
            node_id,
            instance_uid,
        }
    }
}
