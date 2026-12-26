// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListedSandbox {
    /// The template version's artifact ID.
    #[serde(rename = "templateID")]
    pub template_id: String,
    #[serde(rename = "sandboxID")]
    pub sandbox_id: String,
    /// Always empty.
    #[serde(rename = "clientID")]
    pub client_id: String,
    /// The sandbox's creation time, RFC 3339 in UTC.
    #[serde(rename = "startedAt")]
    pub started_at: String,
    /// RFC 3339 in UTC: the running deadline; the last change time when paused; `9999-12-31T23:59:59Z` for none.
    #[serde(rename = "endAt")]
    pub end_at: String,
    #[serde(rename = "cpuCount")]
    pub cpu_count: u64,
    /// MiB.
    #[serde(rename = "memoryMB")]
    pub memory_mb: u64,
    /// The writable disk in MiB.
    #[serde(rename = "diskSizeMB")]
    pub disk_size_mb: u64,
    /// The sandbox's labels. An empty map is absent.
    #[serde(rename = "metadata")]
    pub metadata: std::collections::HashMap<String, String>,
    #[serde(rename = "state")]
    pub state: models::SandboxState,
    /// The SDK daemon release of the tools the sandbox runs.
    #[serde(rename = "envdVersion")]
    pub envd_version: String,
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

impl ListedSandbox {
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
        paused_retention_seconds: Option<u64>,
        expires_at: Option<String>,
    ) -> ListedSandbox {
        ListedSandbox {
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
            paused_retention_seconds,
            expires_at,
        }
    }
}
