// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreDistributedTemplates {
    #[serde(rename = "templates")]
    pub templates: Vec<models::RegisteredTemplateRef>,
    /// Versions beside the latest of their names that the list had no room for; a start that restores one of them finds nothing ahead on its node.
    #[serde(rename = "left_out")]
    pub left_out: u32,
}

impl StoreDistributedTemplates {
    pub fn new(
        templates: Vec<models::RegisteredTemplateRef>,
        left_out: u32,
    ) -> StoreDistributedTemplates {
        StoreDistributedTemplates {
            templates,
            left_out,
        }
    }
}
