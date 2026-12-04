// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateReadiness {
    #[serde(rename = "probe")]
    pub probe: models::ReadinessProbe,
    #[serde(rename = "period_ms")]
    pub period_ms: u32,
    #[serde(rename = "timeout_secs")]
    pub timeout_secs: u32,
}

impl TemplateReadiness {
    pub fn new(
        probe: models::ReadinessProbe,
        period_ms: u32,
        timeout_secs: u32,
    ) -> TemplateReadiness {
        TemplateReadiness {
            probe,
            period_ms,
            timeout_secs,
        }
    }
}
