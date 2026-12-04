// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateStartupRecord {
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "template")]
    pub template: String,
    #[serde(rename = "startup")]
    pub startup: models::TemplateStartup,
}

impl StoreTemplateStartupRecord {
    pub fn new(
        owner: String,
        template: String,
        startup: models::TemplateStartup,
    ) -> StoreTemplateStartupRecord {
        StoreTemplateStartupRecord {
            owner,
            template,
            startup,
        }
    }
}
