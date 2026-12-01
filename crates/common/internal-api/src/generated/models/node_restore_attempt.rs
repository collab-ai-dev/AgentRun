// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreAttempt {
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
}

impl NodeRestoreAttempt {
    pub fn new(tenancy: String, operation_id: agentrun_identity::Uuid) -> NodeRestoreAttempt {
        NodeRestoreAttempt {
            tenancy,
            operation_id,
        }
    }
}
