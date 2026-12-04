// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffAssignRequest {
    #[serde(rename = "expect_tenancy")]
    pub expect_tenancy: String,
    #[serde(rename = "target")]
    pub target: models::NodeInstanceKey,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
}

impl HandoffAssignRequest {
    pub fn new(
        expect_tenancy: String,
        target: models::NodeInstanceKey,
        operation_id: agentrun_identity::Uuid,
        lease_until: i64,
    ) -> HandoffAssignRequest {
        HandoffAssignRequest {
            expect_tenancy,
            target,
            operation_id,
            lease_until,
        }
    }
}
