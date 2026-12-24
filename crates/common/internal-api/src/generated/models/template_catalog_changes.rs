// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogChanges {
    #[serde(rename = "generation")]
    pub generation: u64,
    #[serde(rename = "entries")]
    pub entries: Vec<models::TemplateCatalogEntry>,
    #[serde(rename = "complete")]
    pub complete: bool,
}

impl TemplateCatalogChanges {
    pub fn new(
        generation: u64,
        entries: Vec<models::TemplateCatalogEntry>,
        complete: bool,
    ) -> TemplateCatalogChanges {
        TemplateCatalogChanges {
            generation,
            entries,
            complete,
        }
    }
}
