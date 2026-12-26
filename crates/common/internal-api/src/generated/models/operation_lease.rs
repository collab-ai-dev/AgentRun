// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationLease {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    /// Whether the lease is the caller's. The rest of the answer is of whoever holds it.
    #[serde(rename = "granted")]
    pub granted: bool,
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
        granted: bool,
        holder: String,
        fence: u64,
        lease_until: i64,
    ) -> OperationLease {
        OperationLease {
            operation_id,
            granted,
            holder,
            fence,
            lease_until,
        }
    }
}
