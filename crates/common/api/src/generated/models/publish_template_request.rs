// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// PublishTemplateRequest : Register the next version of the caller's template `name` from this sandbox.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishTemplateRequest {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "object_compression", skip_serializing_if = "Option::is_none")]
    pub object_compression: Option<models::ObjectCompression>,
    #[serde(rename = "published", skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<String>>,
    #[serde(rename = "memory", skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "tools_release", skip_serializing_if = "Option::is_none")]
    pub tools_release: Option<String>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl PublishTemplateRequest {
    /// Register the next version of the caller's template `name` from this sandbox.
    pub fn new(name: String, origin: String) -> PublishTemplateRequest {
        PublishTemplateRequest {
            name,
            origin,
            start: None,
            object_compression: None,
            published: None,
            grants: None,
            memory: None,
            memory_compression: None,
            tools_release: None,
            drop_page_cache: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Memory {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "source")]
    Source,
}

impl Default for Memory {
    fn default() -> Memory {
        Self::None
    }
}
