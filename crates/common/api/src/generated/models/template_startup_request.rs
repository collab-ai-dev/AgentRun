// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateStartupRequest {
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "class", skip_serializing_if = "Option::is_none")]
    pub class: Option<models::SandboxClass>,
    #[serde(rename = "node_class", skip_serializing_if = "Option::is_none")]
    pub node_class: Option<models::NodeClass>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    /// False fills nothing into the build node's hydration store for this build. Part of the request's identity only where named.
    #[serde(rename = "hydrate", skip_serializing_if = "Option::is_none")]
    pub hydrate: Option<bool>,
}

impl TemplateStartupRequest {
    pub fn new() -> TemplateStartupRequest {
        TemplateStartupRequest {
            version: None,
            vcpus: None,
            mem_mib: None,
            class: None,
            node_class: None,
            memory_compression: None,
            hydrate: None,
        }
    }
}
