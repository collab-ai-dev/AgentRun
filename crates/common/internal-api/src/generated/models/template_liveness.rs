// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateLiveness {
    #[serde(rename = "probe")]
    pub probe: models::TemplateLivenessProbe,
    #[serde(rename = "period_ms")]
    pub period_ms: u32,
    #[serde(rename = "timeout_ms")]
    pub timeout_ms: u32,
    #[serde(rename = "failure_threshold")]
    pub failure_threshold: u32,
    #[serde(rename = "initial_delay_ms", skip_serializing_if = "Option::is_none")]
    pub initial_delay_ms: Option<u32>,
}

impl TemplateLiveness {
    pub fn new(
        probe: models::TemplateLivenessProbe,
        period_ms: u32,
        timeout_ms: u32,
        failure_threshold: u32,
    ) -> TemplateLiveness {
        TemplateLiveness {
            probe,
            period_ms,
            timeout_ms,
            failure_threshold,
            initial_delay_ms: None,
        }
    }
}
