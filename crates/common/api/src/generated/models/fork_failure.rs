// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkFailure {
    #[serde(rename = "code")]
    pub code: models::ErrorCode,
    /// Whether asking for these children again may start them.
    #[serde(rename = "retryable")]
    pub retryable: bool,
    #[serde(rename = "count")]
    pub count: u64,
}

impl ForkFailure {
    pub fn new(code: models::ErrorCode, retryable: bool, count: u64) -> ForkFailure {
        ForkFailure {
            code,
            retryable,
            count,
        }
    }
}
