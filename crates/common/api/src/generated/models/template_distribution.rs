// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateDistribution {
    /// The level asked; null once withdrawn.
    #[serde(rename = "level", deserialize_with = "Option::deserialize")]
    pub level: Option<models::DistributionLevel>,
    #[serde(rename = "flat_disk")]
    pub flat_disk: bool,
    #[serde(rename = "flat_memory")]
    pub flat_memory: bool,
    /// The nodes that hold each level.
    #[serde(rename = "holders")]
    pub holders: Vec<models::DistributionHolders>,
    #[serde(rename = "flat_disk_nodes")]
    pub flat_disk_nodes: Vec<String>,
    #[serde(rename = "flat_memory_nodes")]
    pub flat_memory_nodes: Vec<String>,
}

impl TemplateDistribution {
    pub fn new(
        level: Option<models::DistributionLevel>,
        flat_disk: bool,
        flat_memory: bool,
        holders: Vec<models::DistributionHolders>,
        flat_disk_nodes: Vec<String>,
        flat_memory_nodes: Vec<String>,
    ) -> TemplateDistribution {
        TemplateDistribution {
            level,
            flat_disk,
            flat_memory,
            holders,
            flat_disk_nodes,
            flat_memory_nodes,
        }
    }
}
