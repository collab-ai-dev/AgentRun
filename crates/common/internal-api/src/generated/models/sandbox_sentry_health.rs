// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxSentryHealth : The sentry's watchdog check: the tenant threads and the control requests stuck in it, whether its thread table stays held, and a dispatch of async events that does not end.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryHealth {
    #[serde(rename = "timeout_ms")]
    pub timeout_ms: u64,
    #[serde(rename = "table_busy")]
    pub table_busy: bool,
    #[serde(rename = "async_stuck_ms")]
    pub async_stuck_ms: u64,
    #[serde(rename = "stuck")]
    pub stuck: Vec<models::SandboxSentryStuck>,
}

impl SandboxSentryHealth {
    /// The sentry's watchdog check: the tenant threads and the control requests stuck in it, whether its thread table stays held, and a dispatch of async events that does not end.
    pub fn new(
        timeout_ms: u64,
        table_busy: bool,
        async_stuck_ms: u64,
        stuck: Vec<models::SandboxSentryStuck>,
    ) -> SandboxSentryHealth {
        SandboxSentryHealth {
            timeout_ms,
            table_busy,
            async_stuck_ms,
            stuck,
        }
    }
}
