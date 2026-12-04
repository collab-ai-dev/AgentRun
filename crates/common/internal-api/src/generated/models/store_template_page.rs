// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplatePage {
    #[serde(rename = "templates")]
    pub templates: Vec<models::StoreTemplateRecord>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl StoreTemplatePage {
    pub fn new(
        templates: Vec<models::StoreTemplateRecord>,
        next: Option<String>,
    ) -> StoreTemplatePage {
        StoreTemplatePage { templates, next }
    }
}
