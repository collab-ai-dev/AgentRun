// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Error {
    /// The HTTP status.
    #[serde(rename = "code")]
    pub code: u64,
    #[serde(rename = "message")]
    pub message: String,
}

impl Error {
    pub fn new(code: u64, message: String) -> Error {
        Error { code, message }
    }
}
