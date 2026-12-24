// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateRegistration : Register a template version. The same content answers the version that holds it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateRegistration {
    #[serde(rename = "backend")]
    pub backend: models::Backend,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    /// The image manifest whose digest is `manifest_digest`.
    #[serde(rename = "manifest")]
    pub manifest: serde_json::Value,
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<serde_json::Value>>,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "root")]
    pub root: models::ObjectCopy,
    /// The copy of every object the manifests name.
    #[serde(rename = "copies")]
    pub copies: Vec<models::ObjectCopy>,
    /// The root disk's size in bytes, as its disk chain document states it: what each start of the version is charged at least. The publishing tool reports it.
    #[serde(rename = "virtual_size", skip_serializing_if = "Option::is_none")]
    pub virtual_size: Option<u64>,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "mount_slots", skip_serializing_if = "Option::is_none")]
    pub mount_slots: Option<Vec<models::TemplateMountSlot>>,
    #[serde(rename = "published", skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<String>>,
    #[serde(rename = "runtime", skip_serializing_if = "Option::is_none")]
    pub runtime: Option<models::TemplateRuntime>,
    #[serde(rename = "tools_release", skip_serializing_if = "Option::is_none")]
    pub tools_release: Option<String>,
}

impl TemplateRegistration {
    /// Register a template version. The same content answers the version that holds it.
    pub fn new(
        backend: models::Backend,
        manifest_digest: String,
        manifest: serde_json::Value,
        origin: String,
        root: models::ObjectCopy,
        copies: Vec<models::ObjectCopy>,
    ) -> TemplateRegistration {
        TemplateRegistration {
            backend,
            manifest_digest,
            manifest,
            lower_manifests: None,
            origin,
            root,
            copies,
            virtual_size: None,
            start: None,
            mount_slots: None,
            published: None,
            grants: None,
            runtime: None,
            tools_release: None,
        }
    }
}
