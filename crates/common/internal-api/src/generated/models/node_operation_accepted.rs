// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeOperationAccepted {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "disposition_url")]
    pub disposition_url: String,
    #[serde(rename = "current_phase")]
    pub current_phase: models::NodeOperationPhase,
}

impl NodeOperationAccepted {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        disposition_url: String,
        current_phase: models::NodeOperationPhase,
    ) -> NodeOperationAccepted {
        NodeOperationAccepted {
            operation_id,
            disposition_url,
            current_phase,
        }
    }
}
