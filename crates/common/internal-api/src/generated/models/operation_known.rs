// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationKnown {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    /// The newest revision the reader holds.
    #[serde(rename = "revision")]
    pub revision: u64,
}

impl OperationKnown {
    pub fn new(operation_id: agentrun_identity::Uuid, revision: u64) -> OperationKnown {
        OperationKnown {
            operation_id,
            revision,
        }
    }
}
