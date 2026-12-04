// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateDistribution {
    #[serde(rename = "reader")]
    pub reader: String,
    #[serde(rename = "distribution", deserialize_with = "Option::deserialize")]
    pub distribution: Option<models::DistributionLevel>,
    #[serde(rename = "flat_disk")]
    pub flat_disk: bool,
    #[serde(rename = "flat_memory")]
    pub flat_memory: bool,
}

impl StoreTemplateDistribution {
    pub fn new(
        reader: String,
        distribution: Option<models::DistributionLevel>,
        flat_disk: bool,
        flat_memory: bool,
    ) -> StoreTemplateDistribution {
        StoreTemplateDistribution {
            reader,
            distribution,
            flat_disk,
            flat_memory,
        }
    }
}
