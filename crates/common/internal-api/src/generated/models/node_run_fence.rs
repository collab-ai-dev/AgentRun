// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRunFence {
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
}

impl NodeRunFence {
    pub fn new(tenancy: String, execution_id: agentrun_identity::Uuid) -> NodeRunFence {
        NodeRunFence {
            tenancy,
            execution_id,
        }
    }
}
