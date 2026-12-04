// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxSentryReport : What one sentry of the guest reported at one drain of its recording, where the drain found something: lines of its log, a finding of its watchdog, an error, or a sample of the guest past its watermark. launcher agent is the sentry that the guest's agent started, oci one that agentrun-sentry-oci started for the container that container names.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryReport {
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "stored_at_ms")]
    pub stored_at_ms: u64,
    #[serde(rename = "launcher")]
    pub launcher: models::SandboxSentryLauncher,
    #[serde(rename = "container", skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(rename = "log")]
    pub log: String,
    #[serde(rename = "log_dropped_bytes")]
    pub log_dropped_bytes: u64,
    #[serde(rename = "metrics")]
    pub metrics: Vec<models::SandboxSentryMetric>,
    #[serde(rename = "health")]
    pub health: models::SandboxSentryHealth,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SandboxSentryReport {
    /// What one sentry of the guest reported at one drain of its recording, where the drain found something: lines of its log, a finding of its watchdog, an error, or a sample of the guest past its watermark. launcher agent is the sentry that the guest's agent started, oci one that agentrun-sentry-oci started for the container that container names.
    pub fn new(
        execution_id: agentrun_identity::Uuid,
        stored_at_ms: u64,
        launcher: models::SandboxSentryLauncher,
        log: String,
        log_dropped_bytes: u64,
        metrics: Vec<models::SandboxSentryMetric>,
        health: models::SandboxSentryHealth,
    ) -> SandboxSentryReport {
        SandboxSentryReport {
            execution_id,
            stored_at_ms,
            launcher,
            container: None,
            log,
            log_dropped_bytes,
            metrics,
            health,
            error: None,
        }
    }
}
