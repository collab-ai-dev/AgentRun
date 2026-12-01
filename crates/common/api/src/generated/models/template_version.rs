// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateVersion : One version of a template.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateVersion {
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    /// N of `owner/name@N`; never reused.
    #[serde(rename = "version")]
    pub version: u64,
    #[serde(rename = "backend")]
    pub backend: models::Backend,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "start", deserialize_with = "Option::deserialize")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "mount_slots")]
    pub mount_slots: Vec<models::TemplateMountSlot>,
    #[serde(rename = "tools_release", deserialize_with = "Option::deserialize")]
    pub tools_release: Option<String>,
    #[serde(rename = "published")]
    pub published: bool,
    #[serde(rename = "startups")]
    pub startups: Vec<models::StartupCheckpoint>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
}

impl TemplateVersion {
    /// One version of a template.
    pub fn new(
        owner: String,
        name: String,
        version: u64,
        backend: models::Backend,
        manifest_digest: String,
        origin: String,
        start: Option<models::TemplateStart>,
        mount_slots: Vec<models::TemplateMountSlot>,
        tools_release: Option<String>,
        published: bool,
        startups: Vec<models::StartupCheckpoint>,
        created_at_ms: u64,
    ) -> TemplateVersion {
        TemplateVersion {
            owner,
            name,
            version,
            backend,
            manifest_digest,
            origin,
            start,
            mount_slots,
            tools_release,
            published,
            startups,
            created_at_ms,
        }
    }
}
