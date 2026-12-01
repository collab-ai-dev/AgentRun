// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreDistributedTemplates {
    #[serde(rename = "templates")]
    pub templates: Vec<models::RegisteredTemplateRef>,
}

impl StoreDistributedTemplates {
    pub fn new(templates: Vec<models::RegisteredTemplateRef>) -> StoreDistributedTemplates {
        StoreDistributedTemplates { templates }
    }
}
