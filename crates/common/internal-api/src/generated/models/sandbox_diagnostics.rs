// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxDiagnostics : The samples this node stored for the sandbox, oldest first. A sandbox that moved keeps the samples of its earlier nodes on those nodes.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxDiagnostics {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "samples")]
    pub samples: Vec<models::SandboxDiagnosticsSample>,
    #[serde(rename = "truncated")]
    pub truncated: bool,
    #[serde(rename = "sentries", skip_serializing_if = "Option::is_none")]
    pub sentries: Option<Vec<models::SandboxSentryReport>>,
}

impl SandboxDiagnostics {
    /// The samples this node stored for the sandbox, oldest first. A sandbox that moved keeps the samples of its earlier nodes on those nodes.
    pub fn new(
        sandbox_id: String,
        samples: Vec<models::SandboxDiagnosticsSample>,
        truncated: bool,
    ) -> SandboxDiagnostics {
        SandboxDiagnostics {
            sandbox_id,
            samples,
            truncated,
            sentries: None,
        }
    }
}
