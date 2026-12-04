// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxAutoResumeConfig {
    /// Whether traffic resumes the paused sandbox.
    #[serde(rename = "enabled")]
    pub enabled: bool,
}

impl SandboxAutoResumeConfig {
    pub fn new(enabled: bool) -> SandboxAutoResumeConfig {
        SandboxAutoResumeConfig { enabled }
    }
}
