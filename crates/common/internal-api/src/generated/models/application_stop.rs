// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationStop {
    #[serde(rename = "argv")]
    pub argv: Vec<String>,
    #[serde(rename = "timeout_ms")]
    pub timeout_ms: u64,
}

impl ApplicationStop {
    pub fn new(argv: Vec<String>, timeout_ms: u64) -> ApplicationStop {
        ApplicationStop { argv, timeout_ms }
    }
}
