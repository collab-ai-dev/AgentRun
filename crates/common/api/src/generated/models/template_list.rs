// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateList {
    #[serde(rename = "templates")]
    pub templates: Vec<models::Template>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl TemplateList {
    pub fn new(templates: Vec<models::Template>, next_cursor: Option<String>) -> TemplateList {
        TemplateList {
            templates,
            next_cursor,
        }
    }
}
