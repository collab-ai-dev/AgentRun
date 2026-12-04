// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxDiagnosticsSample {
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "stored_at_ms")]
    pub stored_at_ms: u64,
    #[serde(rename = "instance")]
    pub instance: models::SandboxDiagnosticsInstance,
    #[serde(rename = "sample")]
    pub sample: models::GuestDiagnosticSample,
}

impl SandboxDiagnosticsSample {
    pub fn new(
        execution_id: agentrun_identity::Uuid,
        stored_at_ms: u64,
        instance: models::SandboxDiagnosticsInstance,
        sample: models::GuestDiagnosticSample,
    ) -> SandboxDiagnosticsSample {
        SandboxDiagnosticsSample {
            execution_id,
            stored_at_ms,
            instance,
            sample,
        }
    }
}
