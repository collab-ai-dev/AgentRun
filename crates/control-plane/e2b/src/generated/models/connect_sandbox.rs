// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectSandbox {
    /// Seconds from now; 0 changes nothing. At most 604,800 where it extends.
    #[serde(rename = "timeout")]
    pub timeout: u64,
}

impl ConnectSandbox {
    pub fn new(timeout: u64) -> ConnectSandbox {
        ConnectSandbox { timeout }
    }
}
