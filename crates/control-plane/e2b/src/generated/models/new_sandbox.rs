// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSandbox {
    /// `name`, `owner/name`, or either with `:N` (N at least 1) naming a version. A bare name is the caller's own template. Anything else is refused.
    #[serde(rename = "templateID")]
    pub template_id: String,
    /// The TTL in seconds.
    #[serde(rename = "timeout", skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// Pause at the deadline instead of killing.
    #[serde(rename = "autoPause", skip_serializing_if = "Option::is_none")]
    pub auto_pause: Option<bool>,
    /// With `autoPause`, false takes a filesystem-only pause at the deadline.
    #[serde(rename = "autoPauseMemory", skip_serializing_if = "Option::is_none")]
    pub auto_pause_memory: Option<bool>,
    #[serde(rename = "autoResume", skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<models::SandboxAutoResumeConfig>,
    /// Accepted and ignored; the daemon always requires its credential.
    #[serde(rename = "secure", skip_serializing_if = "Option::is_none")]
    pub secure: Option<bool>,
    /// False closes egress as a deny of `0.0.0.0/0` does.
    #[serde(
        rename = "allow_internet_access",
        skip_serializing_if = "Option::is_none"
    )]
    pub allow_internet_access: Option<bool>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::SandboxNetworkConfig>,
    /// The sandbox's labels. An empty map is absent.
    #[serde(rename = "metadata", skip_serializing_if = "Option::is_none")]
    pub metadata: Option<std::collections::HashMap<String, String>>,
    /// The sandbox environment: names of `[A-Za-z_][A-Za-z0-9_]*` and at most 256 bytes, values of at most 32,768 bytes, 131,072 bytes in all. Reserved names are refused. An empty map is absent, so the template's defaults apply.
    #[serde(rename = "envVars", skip_serializing_if = "Option::is_none")]
    pub env_vars: Option<std::collections::HashMap<String, String>>,
    /// Not served; refused.
    #[serde(rename = "mcp", skip_serializing_if = "Option::is_none")]
    pub mcp: Option<serde_json::Value>,
    #[serde(rename = "volumeMounts", skip_serializing_if = "Option::is_none")]
    pub volume_mounts: Option<Vec<models::SandboxVolumeMount>>,
}

impl NewSandbox {
    pub fn new(template_id: String) -> NewSandbox {
        NewSandbox {
            template_id,
            timeout: None,
            auto_pause: None,
            auto_pause_memory: None,
            auto_resume: None,
            secure: None,
            allow_internet_access: None,
            network: None,
            metadata: None,
            env_vars: None,
            mcp: None,
            volume_mounts: None,
        }
    }
}
