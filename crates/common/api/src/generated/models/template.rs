// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// Template : A template name at its latest version.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "latest")]
    pub latest: models::TemplateVersion,
}

impl Template {
    /// A template name at its latest version.
    pub fn new(owner: String, name: String, latest: models::TemplateVersion) -> Template {
        Template {
            owner,
            name,
            latest,
        }
    }
}
