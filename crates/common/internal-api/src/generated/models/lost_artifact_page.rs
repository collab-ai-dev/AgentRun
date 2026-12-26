// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LostArtifactPage {
    #[serde(rename = "artifacts")]
    pub artifacts: Vec<models::LostArtifact>,
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl LostArtifactPage {
    pub fn new(artifacts: Vec<models::LostArtifact>, next: Option<String>) -> LostArtifactPage {
        LostArtifactPage { artifacts, next }
    }
}
