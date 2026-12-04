// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTemplatePublishRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "object_compression")]
    pub object_compression: models::ObjectCompression,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "source")]
    pub source: models::RegisteredTemplateRef,
    #[serde(rename = "startup", skip_serializing_if = "Option::is_none")]
    pub startup: Option<models::NodePublishStartup>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl NodeTemplatePublishRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        sandbox_id: String,
        object_compression: models::ObjectCompression,
        origin: String,
        source: models::RegisteredTemplateRef,
    ) -> NodeTemplatePublishRequest {
        NodeTemplatePublishRequest {
            mutation,
            sandbox_id,
            object_compression,
            origin,
            source,
            startup: None,
            drop_page_cache: None,
        }
    }
}
