// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateVersionList : Oldest first.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateVersionList {
    #[serde(rename = "versions")]
    pub versions: Vec<models::TemplateVersion>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl TemplateVersionList {
    /// Oldest first.
    pub fn new(
        versions: Vec<models::TemplateVersion>,
        next_cursor: Option<String>,
    ) -> TemplateVersionList {
        TemplateVersionList {
            versions,
            next_cursor,
        }
    }
}
