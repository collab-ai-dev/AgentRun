// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingAnchorExpectation {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
}

impl PendingAnchorExpectation {
    pub fn new(
        kind: Kind,
        owner: models::NodeInstanceKey,
        tenancy: String,
        operation_id: agentrun_identity::Uuid,
    ) -> PendingAnchorExpectation {
        PendingAnchorExpectation {
            kind,
            owner,
            tenancy,
            operation_id,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "pending")]
    Pending,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Pending
    }
}
