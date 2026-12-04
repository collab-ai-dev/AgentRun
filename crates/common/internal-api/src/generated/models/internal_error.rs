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
            retryable,
            request_id,
        }
    }
}
