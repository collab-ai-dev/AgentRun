// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogPage {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
    #[serde(rename = "generation")]
    pub generation: u64,
    #[serde(rename = "entries")]
    pub entries: Vec<models::TemplateCatalogEntry>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl TemplateCatalogPage {
    pub fn new(
        epoch: String,
        generation: u64,
        entries: Vec<models::TemplateCatalogEntry>,
        next: Option<String>,
    ) -> TemplateCatalogPage {
        TemplateCatalogPage {
            epoch,
            generation,
            entries,
            next,
        }
    }
}
