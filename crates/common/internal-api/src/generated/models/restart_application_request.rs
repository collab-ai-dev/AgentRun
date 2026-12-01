// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartApplicationRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "expected_epoch")]
    pub expected_epoch: String,
    #[serde(rename = "expected_revision")]
    pub expected_revision: u64,
    #[serde(rename = "expected_generation")]
    pub expected_generation: u64,
    #[serde(rename = "timeout_ms", skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl RestartApplicationRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        expected_epoch: String,
        expected_revision: u64,
        expected_generation: u64,
    ) -> RestartApplicationRequest {
        RestartApplicationRequest {
            operation_id,
            expected_epoch,
            expected_revision,
            expected_generation,
            timeout_ms: None,
        }
    }
}
