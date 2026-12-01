// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogVersion {
    #[serde(rename = "record")]
    pub record: models::StoreTemplateRecord,
    #[serde(rename = "published")]
    pub published: bool,
    #[serde(rename = "grants")]
    pub grants: Vec<String>,
    #[serde(rename = "ready")]
    pub ready: bool,
}

impl TemplateCatalogVersion {
    pub fn new(
        record: models::StoreTemplateRecord,
        published: bool,
        grants: Vec<String>,
        ready: bool,
    ) -> TemplateCatalogVersion {
        TemplateCatalogVersion {
            record,
            published,
            grants,
            ready,
        }
    }
}
