// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxSentryDump : One sentry of the guest at the request: the stack of each of its threads, read from outside it, the newest lines of its log and its watchdog's check.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryDump {
    #[serde(rename = "launcher")]
    pub launcher: models::SandboxSentryLauncher,
    #[serde(rename = "container", skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(rename = "dump", skip_serializing_if = "Option::is_none")]
    pub dump: Option<String>,
    #[serde(rename = "log")]
    pub log: String,
    #[serde(rename = "health")]
    pub health: models::SandboxSentryHealth,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SandboxSentryDump {
    /// One sentry of the guest at the request: the stack of each of its threads, read from outside it, the newest lines of its log and its watchdog's check.
    pub fn new(
        launcher: models::SandboxSentryLauncher,
        log: String,
        health: models::SandboxSentryHealth,
    ) -> SandboxSentryDump {
        SandboxSentryDump {
            launcher,
            container: None,
            dump: None,
            log,
            health,
            error: None,
        }
    }
}
