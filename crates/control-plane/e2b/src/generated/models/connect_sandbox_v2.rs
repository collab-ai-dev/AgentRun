// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectSandboxV2 {
    /// Seconds from now; 0 changes nothing. At most 604,800 where it extends.
    #[serde(rename = "timeout", skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

impl ConnectSandboxV2 {
    pub fn new() -> ConnectSandboxV2 {
        ConnectSandboxV2 { timeout: None }
    }
}
