// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplatePublishPlan {
    #[serde(rename = "request")]
    pub request: models::NodeTemplatePublishRequest,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "grants")]
    pub grants: Vec<String>,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "startup", skip_serializing_if = "Option::is_none")]
    pub startup: Option<models::PublishedStartupPlan>,
}

impl TemplatePublishPlan {
    pub fn new(
        request: models::NodeTemplatePublishRequest,
        backend: models::NodeBackend,
        name: String,
        artifact_id: String,
        grants: Vec<String>,
    ) -> TemplatePublishPlan {
        TemplatePublishPlan {
            request,
            backend,
            name,
            artifact_id,
            grants,
            start: None,
            startup: None,
        }
    }
}
