// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryBinding {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
}

impl RecoveryBinding {
    pub fn new(
        sandbox_id: String,
        tenancy: String,
        operation_id: agentrun_identity::Uuid,
    ) -> RecoveryBinding {
        RecoveryBinding {
            sandbox_id,
            tenancy,
            operation_id,
        }
    }
}
