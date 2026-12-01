// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInboundHoldResult {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "held_before")]
    pub held_before: bool,
}

impl NodeInboundHoldResult {
    pub fn new(migration_id: agentrun_identity::Uuid, held_before: bool) -> NodeInboundHoldResult {
        NodeInboundHoldResult {
            migration_id,
            held_before,
        }
    }
}
