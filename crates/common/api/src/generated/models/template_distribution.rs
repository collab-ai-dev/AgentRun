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
    /// The nodes the distribution asks; 0 once withdrawn.
    #[serde(rename = "wanted_nodes")]
    pub wanted_nodes: u32,
    /// How many nodes hold each level.
    #[serde(rename = "holders")]
    pub holders: Vec<models::DistributionHolders>,
    #[serde(rename = "flat_disk_nodes")]
    pub flat_disk_nodes: u32,
    #[serde(rename = "flat_memory_nodes")]
    pub flat_memory_nodes: u32,
}

impl TemplateDistribution {
    pub fn new(
        level: Option<models::DistributionLevel>,
        flat_disk: bool,
        flat_memory: bool,
        wanted_nodes: u32,
        holders: Vec<models::DistributionHolders>,
        flat_disk_nodes: u32,
        flat_memory_nodes: u32,
    ) -> TemplateDistribution {
        TemplateDistribution {
            level,
            flat_disk,
            flat_memory,
            wanted_nodes,
            holders,
            flat_disk_nodes,
            flat_memory_nodes,
        }
    }
}
