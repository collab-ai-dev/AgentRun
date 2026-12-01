// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsReleases {
    #[serde(rename = "releases")]
    pub releases: Vec<models::ToolsRelease>,
}

impl ToolsReleases {
    pub fn new(releases: Vec<models::ToolsRelease>) -> ToolsReleases {
        ToolsReleases { releases }
    }
}
