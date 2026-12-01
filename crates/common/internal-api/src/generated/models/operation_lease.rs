// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationLease {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
}

impl OperationLease {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        holder: String,
        fence: u64,
        lease_until: i64,
    ) -> OperationLease {
        OperationLease {
            operation_id,
            holder,
            fence,
            lease_until,
        }
    }
}
