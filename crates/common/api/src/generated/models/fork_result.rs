// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// ForkResult : A standalone node's fork, once every child settled.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkResult {
    #[serde(rename = "operation_id")]
    pub operation_id: String,
    #[serde(rename = "sandboxes")]
    pub sandboxes: Vec<models::Sandbox>,
}

impl ForkResult {
    /// A standalone node's fork, once every child settled.
    pub fn new(operation_id: String, sandboxes: Vec<models::Sandbox>) -> ForkResult {
        ForkResult {
            operation_id,
            sandboxes,
        }
    }
}
