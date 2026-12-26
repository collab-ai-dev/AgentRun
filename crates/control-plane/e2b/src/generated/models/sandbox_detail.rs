// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SandboxDetail {
    /// The template version's artifact ID.
    #[serde(rename = "templateID")]
    pub template_id: String,
    #[serde(rename = "sandboxID")]
    pub sandbox_id: String,
    /// Always empty.
    #[serde(rename = "clientID")]
    pub client_id: String,
    /// RFC 3339 in UTC.
    #[serde(rename = "startedAt")]
    pub started_at: String,
    /// RFC 3339 in UTC.
    #[serde(rename = "endAt")]
    pub end_at: String,
    #[serde(rename = "cpuCount")]
    pub cpu_count: u64,
    #[serde(rename = "memoryMB")]
    pub memory_mb: u64,
    #[serde(rename = "diskSizeMB")]
    pub disk_size_mb: u64,
    /// The sandbox's labels. An empty map is absent.
    #[serde(rename = "metadata")]
    pub metadata: std::collections::HashMap<String, String>,
    #[serde(rename = "state")]
    pub state: models::SandboxState,
    #[serde(rename = "envdVersion")]
    pub envd_version: String,
    /// A fresh data-plane ticket for port 49983.
    #[serde(rename = "envdAccessToken")]
    pub envd_access_token: String,
    #[serde(rename = "domain")]
    pub domain: String,
    #[serde(rename = "lifecycle")]
    pub lifecycle: models::SandboxLifecycle,
    /// Always null, which a later SDK release requires; a paused sandbox is never deleted by its age.
    #[serde(
        rename = "pausedRetentionSeconds",
        deserialize_with = "Option::deserialize"
    )]
    pub paused_retention_seconds: Option<u64>,
    /// Always null: no paused sandbox has a time at which it is deleted.
    #[serde(rename = "expiresAt", deserialize_with = "Option::deserialize")]
    pub expires_at: Option<String>,
}

impl std::fmt::Debug for SandboxDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxDetail")
            .field("template_id", &self.template_id)
            .field("sandbox_id", &self.sandbox_id)
            .field("client_id", &self.client_id)
            .field("started_at", &self.started_at)
            .field("end_at", &self.end_at)
            .field("cpu_count", &self.cpu_count)
            .field("memory_mb", &self.memory_mb)
            .field("disk_size_mb", &self.disk_size_mb)
            .field("metadata", &self.metadata)
            .field("state", &self.state)
            .field("envd_version", &self.envd_version)
            .field("envd_access_token", &"(secret)")
            .field("domain", &self.domain)
            .field("lifecycle", &self.lifecycle)
            .field("paused_retention_seconds", &self.paused_retention_seconds)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl SandboxDetail {
    pub fn new(
        template_id: String,
        sandbox_id: String,
        client_id: String,
        started_at: String,
        end_at: String,
        cpu_count: u64,
        memory_mb: u64,
        disk_size_mb: u64,
        metadata: std::collections::HashMap<String, String>,
        state: models::SandboxState,
        envd_version: String,
        envd_access_token: String,
        domain: String,
        lifecycle: models::SandboxLifecycle,
        paused_retention_seconds: Option<u64>,
        expires_at: Option<String>,
    ) -> SandboxDetail {
        SandboxDetail {
            template_id,
            sandbox_id,
            client_id,
            started_at,
            end_at,
            cpu_count,
            memory_mb,
            disk_size_mb,
            metadata,
            state,
            envd_version,
            envd_access_token,
            domain,
            lifecycle,
            paused_retention_seconds,
            expires_at,
        }
    }
}
