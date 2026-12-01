// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxTimeout {
    /// Seconds from now; at most 604,800.
    #[serde(rename = "timeout")]
    pub timeout: u64,
}

impl SandboxTimeout {
    pub fn new(timeout: u64) -> SandboxTimeout {
        SandboxTimeout { timeout }
    }
}
