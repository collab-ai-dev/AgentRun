// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRootfsCheckpointAccepted {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "blocks")]
    pub blocks: u64,
    #[serde(rename = "installs_revision")]
    pub installs_revision: u64,
}

impl NodeRootfsCheckpointAccepted {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        blocks: u64,
        installs_revision: u64,
    ) -> NodeRootfsCheckpointAccepted {
        NodeRootfsCheckpointAccepted {
            operation_id,
            blocks,
            installs_revision,
        }
    }
}
