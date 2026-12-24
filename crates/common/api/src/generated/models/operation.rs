// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// Operation : The latest snapshot of an operation.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    #[serde(rename = "operation_id")]
    pub operation_id: String,
    #[serde(rename = "kind")]
    pub kind: models::OperationKind,
    #[serde(rename = "state")]
    pub state: models::OperationState,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "resource")]
    pub resource: models::OperationResource,
    /// The operation's result once it succeeded. A template's publication and its startup build name the version in `template`: `owner`, `name`, `version`, `artifact_id`, and the `startup_artifact_id` of the checkpoint they made.
    #[serde(rename = "result", deserialize_with = "Option::deserialize")]
    pub result: Option<serde_json::Value>,
    #[serde(rename = "fork", skip_serializing_if = "Option::is_none")]
    pub fork: Option<models::ForkProgress>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::ErrorBody>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
    #[serde(rename = "updated_at_ms")]
    pub updated_at_ms: u64,
}

impl Operation {
    /// The latest snapshot of an operation.
    pub fn new(
        operation_id: String,
        kind: models::OperationKind,
        state: models::OperationState,
        revision: u64,
        resource: models::OperationResource,
        result: Option<serde_json::Value>,
        error: Option<models::ErrorBody>,
        created_at_ms: u64,
        updated_at_ms: u64,
    ) -> Operation {
        Operation {
            operation_id,
            kind,
            state,
            revision,
            resource,
            result,
            fork: None,
            error,
            created_at_ms,
            updated_at_ms,
        }
    }
}
