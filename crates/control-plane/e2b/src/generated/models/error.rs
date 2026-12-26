// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Error {
    /// The HTTP status.
    #[serde(rename = "code")]
    pub code: u64,
    #[serde(rename = "message")]
    pub message: String,
    /// The cause in one word. The set is open: a cause that has no word of E2B's own has AgentRun's.
    #[serde(rename = "error_code", skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

impl Error {
    pub fn new(code: u64, message: String) -> Error {
        Error {
            code,
            message,
            error_code: None,
        }
    }
}
