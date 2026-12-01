// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiscardRunRequest {
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
}

impl NodeDiscardRunRequest {
    pub fn new(
        instance_uid: agentrun_identity::Uuid,
        tenancy: String,
        execution_id: agentrun_identity::Uuid,
    ) -> NodeDiscardRunRequest {
        NodeDiscardRunRequest {
            instance_uid,
            tenancy,
            execution_id,
        }
    }
}
