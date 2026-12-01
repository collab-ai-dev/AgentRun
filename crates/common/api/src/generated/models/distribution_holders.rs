// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistributionHolders {
    #[serde(rename = "level")]
    pub level: models::DistributionLevel,
    #[serde(rename = "nodes")]
    pub nodes: Vec<String>,
}

impl DistributionHolders {
    pub fn new(level: models::DistributionLevel, nodes: Vec<String>) -> DistributionHolders {
        DistributionHolders { level, nodes }
    }
}
