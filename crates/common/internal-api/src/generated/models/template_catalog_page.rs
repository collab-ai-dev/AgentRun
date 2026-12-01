// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogPage {
    #[serde(rename = "generation")]
    pub generation: u64,
    #[serde(rename = "entries")]
    pub entries: Vec<models::TemplateCatalogEntry>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl TemplateCatalogPage {
    pub fn new(
        generation: u64,
        entries: Vec<models::TemplateCatalogEntry>,
        next: Option<String>,
    ) -> TemplateCatalogPage {
        TemplateCatalogPage {
            generation,
            entries,
            next,
        }
    }
}
