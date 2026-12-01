// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateDistributionRequest : A settled form at a level that does not take it is refused.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateDistributionRequest {
    #[serde(rename = "level")]
    pub level: models::DistributionLevel,
    #[serde(rename = "flat_disk", skip_serializing_if = "Option::is_none")]
    pub flat_disk: Option<bool>,
    #[serde(rename = "flat_memory", skip_serializing_if = "Option::is_none")]
    pub flat_memory: Option<bool>,
}

impl TemplateDistributionRequest {
    /// A settled form at a level that does not take it is refused.
    pub fn new(level: models::DistributionLevel) -> TemplateDistributionRequest {
        TemplateDistributionRequest {
            level,
            flat_disk: None,
            flat_memory: None,
        }
    }
}
