// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// LimitsRequest : Each rate of disk and egress at most the class's ceiling per vCPU times the vCPUs; each value of `flows` at most the class's ceiling, whatever the vCPUs.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsRequest {
    #[serde(rename = "disk", skip_serializing_if = "Option::is_none")]
    pub disk: Option<models::RateRequest>,
    #[serde(rename = "egress", skip_serializing_if = "Option::is_none")]
    pub egress: Option<models::RateRequest>,
    #[serde(rename = "flows", skip_serializing_if = "Option::is_none")]
    pub flows: Option<models::FlowLimits>,
}

impl LimitsRequest {
    /// Each rate of disk and egress at most the class's ceiling per vCPU times the vCPUs; each value of `flows` at most the class's ceiling, whatever the vCPUs.
    pub fn new() -> LimitsRequest {
        LimitsRequest {
            disk: None,
            egress: None,
            flows: None,
        }
    }
}
