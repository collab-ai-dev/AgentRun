// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogEntry {
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "latest")]
    pub latest: models::TemplateCatalogVersion,
    #[serde(rename = "ready_snapshot", deserialize_with = "Option::deserialize")]
    pub ready_snapshot: Option<models::TemplateCatalogVersion>,
}

impl TemplateCatalogEntry {
    pub fn new(
        owner: String,
        name: String,
        latest: models::TemplateCatalogVersion,
        ready_snapshot: Option<models::TemplateCatalogVersion>,
    ) -> TemplateCatalogEntry {
        TemplateCatalogEntry {
            owner,
            name,
            latest,
            ready_snapshot,
        }
    }
}
