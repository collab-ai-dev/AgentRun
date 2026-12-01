// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxDiagnosticsRequest : Records the guest's resources and largest processes for later diagnosis. Absent, or enabled false, records nothing and costs nothing.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxDiagnosticsRequest {
    #[serde(rename = "enabled")]
    pub enabled: bool,
    #[serde(rename = "period_secs", skip_serializing_if = "Option::is_none")]
    pub period_secs: Option<u32>,
    #[serde(rename = "top_n", skip_serializing_if = "Option::is_none")]
    pub top_n: Option<u32>,
    #[serde(rename = "watermark_percent", skip_serializing_if = "Option::is_none")]
    pub watermark_percent: Option<u32>,
    #[serde(rename = "include_cmdline", skip_serializing_if = "Option::is_none")]
    pub include_cmdline: Option<bool>,
}

impl SandboxDiagnosticsRequest {
    /// Records the guest's resources and largest processes for later diagnosis. Absent, or enabled false, records nothing and costs nothing.
    pub fn new(enabled: bool) -> SandboxDiagnosticsRequest {
        SandboxDiagnosticsRequest {
            enabled,
            period_secs: None,
            top_n: None,
            watermark_percent: None,
            include_cmdline: None,
        }
    }
}
