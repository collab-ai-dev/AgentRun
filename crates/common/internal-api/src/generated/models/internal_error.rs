// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalError {
    #[serde(rename = "code")]
    pub code: models::InternalErrorCode,
    #[serde(rename = "message")]
    pub message: String,
    /// What the peer says to the tenant whose request it refused. It names no node, address, path of a host or other tenant. The message is for the operator and goes to the log only.
    #[serde(rename = "public_detail", skip_serializing_if = "Option::is_none")]
    pub public_detail: Option<String>,
    #[serde(rename = "retryable")]
    pub retryable: bool,
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
}

impl InternalError {
    pub fn new(
        code: models::InternalErrorCode,
        message: String,
        retryable: bool,
        request_id: agentrun_identity::Uuid,
    ) -> InternalError {
        InternalError {
            code,
            message,
            public_detail: None,
            retryable,
            request_id,
        }
    }
}
