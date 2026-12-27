// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NewSandboxV2 : `NewSandbox` as a later SDK release sends it: it may name a size, and does not name `secure`.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSandboxV2 {
    /// As in `NewSandbox`.
    #[serde(rename = "templateID")]
    pub template_id: String,
    /// The TTL in seconds.
    #[serde(rename = "timeout", skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// The vCPUs. Absent takes those of the template's start.
    #[serde(rename = "cpuCount", skip_serializing_if = "Option::is_none")]
    pub cpu_count: Option<u64>,
    /// The memory in MiB. Absent takes that of the template's start.
    #[serde(rename = "memoryMB", skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// Pause at the deadline instead of killing.
    #[serde(rename = "autoPause", skip_serializing_if = "Option::is_none")]
    pub auto_pause: Option<bool>,
    /// With `autoPause`, false takes a filesystem-only pause at the deadline.
    #[serde(rename = "autoPauseMemory", skip_serializing_if = "Option::is_none")]
    pub auto_pause_memory: Option<bool>,
    #[serde(rename = "autoResume", skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<models::SandboxAutoResumeConfig>,
    /// Null, as absent, keeps a paused sandbox whatever its age. A number is refused.
    #[serde(
        rename = "pausedRetentionSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub paused_retention_seconds: Option<u64>,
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
    /// Not served; refused unless it is empty.
    #[serde(rename = "mcp", skip_serializing_if = "Option::is_none")]
    pub mcp: Option<serde_json::Value>,
    #[serde(rename = "volumeMounts", skip_serializing_if = "Option::is_none")]
    pub volume_mounts: Option<Vec<models::SandboxVolumeMount>>,
}

impl std::fmt::Debug for NewSandboxV2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewSandboxV2")
            .field("template_id", &self.template_id)
            .field("timeout", &self.timeout)
            .field("cpu_count", &self.cpu_count)
            .field("memory_mb", &self.memory_mb)
            .field("auto_pause", &self.auto_pause)
            .field("auto_pause_memory", &self.auto_pause_memory)
            .field("auto_resume", &self.auto_resume)
            .field("paused_retention_seconds", &self.paused_retention_seconds)
            .field("secure", &self.secure)
            .field("allow_internet_access", &self.allow_internet_access)
            .field("network", &self.network)
            .field("metadata", &self.metadata)
            .field("env_vars", &self.env_vars.as_ref().map(|_| "(secret)"))
            .field("mcp", &self.mcp)
            .field("volume_mounts", &self.volume_mounts)
            .finish()
    }
}

impl NewSandboxV2 {
    /// `NewSandbox` as a later SDK release sends it: it may name a size, and does not name `secure`.
    pub fn new(template_id: String) -> NewSandboxV2 {
        NewSandboxV2 {
            template_id,
            timeout: None,
            cpu_count: None,
            memory_mb: None,
            auto_pause: None,
            auto_pause_memory: None,
            auto_resume: None,
            paused_retention_seconds: None,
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
