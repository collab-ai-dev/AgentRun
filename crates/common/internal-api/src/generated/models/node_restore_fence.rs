// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreFence {
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
}

impl NodeRestoreFence {
    pub fn new(
        tenancy: String,
        operation_id: agentrun_identity::Uuid,
        lease_until: i64,
    ) -> NodeRestoreFence {
        NodeRestoreFence {
            tenancy,
            operation_id,
            lease_until,
        }
    }
}
