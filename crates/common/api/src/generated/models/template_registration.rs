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
    /// The manifest of the root image; its digest is `manifest_digest`.
    #[serde(rename = "manifest")]
    pub manifest: serde_json::Value,
    /// The disk chain document that `manifest` names, byte for byte as it is stored. The version's layers, its runtime and the size of its root disk are read from it.
    #[serde(rename = "chain")]
    pub chain: String,
    /// The manifests of the images that `chain` names (its layers and its image of metadata), each once and no other.
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<serde_json::Value>>,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "root")]
    pub root: models::ObjectCopy,
    /// The copy of every object the manifests name.
    #[serde(rename = "copies")]
    pub copies: Vec<models::ObjectCopy>,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "mount_slots", skip_serializing_if = "Option::is_none")]
    pub mount_slots: Option<Vec<models::TemplateMountSlot>>,
    /// The scratch disks that sandboxes of the version are expected to mount. Each node that holds the version has the empty filesystem of each ready, so that the first create there does not wait for it. It binds no create - one still declares each disk that it mounts.
    #[serde(rename = "scratch_disks", skip_serializing_if = "Option::is_none")]
    pub scratch_disks: Option<Vec<models::TemplateScratchDisk>>,
    #[serde(rename = "published", skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<String>>,
    #[serde(rename = "tools_release", skip_serializing_if = "Option::is_none")]
    pub tools_release: Option<String>,
}

impl TemplateRegistration {
    /// Register a template version. The same content answers the version that holds it.
    pub fn new(
        backend: models::Backend,
        manifest_digest: String,
        manifest: serde_json::Value,
        chain: String,
        origin: String,
        root: models::ObjectCopy,
        copies: Vec<models::ObjectCopy>,
    ) -> TemplateRegistration {
        TemplateRegistration {
            backend,
            manifest_digest,
            manifest,
            chain,
            lower_manifests: None,
            origin,
            root,
            copies,
            start: None,
            mount_slots: None,
            scratch_disks: None,
            published: None,
            grants: None,
            tools_release: None,
        }
    }
}
