// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryDumpsRequest {
    #[serde(rename = "containers", skip_serializing_if = "Option::is_none")]
    pub containers: Option<Vec<String>>,
}

impl SandboxSentryDumpsRequest {
    pub fn new() -> SandboxSentryDumpsRequest {
        SandboxSentryDumpsRequest { containers: None }
    }
}
