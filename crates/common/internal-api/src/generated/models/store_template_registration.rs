// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// StoreTemplateRegistration : A version to register. source_artifact_id names the version that the sandbox booted which became this one, and where that is another tenant's, the readers of the new version must be among its readers.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateRegistration {
    #[serde(rename = "runtime", skip_serializing_if = "Option::is_none")]
    pub runtime: Option<models::TemplateRuntime>,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "created_by")]
    pub created_by: String,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "durable_location")]
    pub durable_location: String,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    /// The copy of each object the manifests name, as the operator's tool uploaded it, exactly the objects of `object_digests`. The store binds each; a new one gets its row, and one that is not `present` refuses the registration.
    #[serde(rename = "copies")]
    pub copies: Vec<models::ObjectCopyRef>,
    /// The manifests of the images the template's root names (its layers and its image of metadata), as the registration carried them, kept with the version.
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<std::collections::HashMap<String, serde_json::Value>>>,
    #[serde(rename = "virtual_size")]
    pub virtual_size: u64,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<String>>,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "startup", skip_serializing_if = "Option::is_none")]
    pub startup: Option<models::TemplateStartup>,
    #[serde(rename = "mount_slots", skip_serializing_if = "Option::is_none")]
    pub mount_slots: Option<Vec<models::TemplateMountSlot>>,
    /// The scratch disks that the version declares.
    #[serde(rename = "scratch_disks", skip_serializing_if = "Option::is_none")]
    pub scratch_disks: Option<Vec<models::TemplateScratchDisk>>,
    /// The objects whose copy, new with this registration, a node read whole and found to hold the bytes the name states. The API server alone sends it.
    #[serde(rename = "verified", skip_serializing_if = "Option::is_none")]
    pub verified: Option<Vec<String>>,
    #[serde(rename = "source_artifact_id", skip_serializing_if = "Option::is_none")]
    pub source_artifact_id: Option<String>,
    #[serde(rename = "tools_release", skip_serializing_if = "Option::is_none")]
    pub tools_release: Option<String>,
}

impl StoreTemplateRegistration {
    /// A version to register. source_artifact_id names the version that the sandbox booted which became this one, and where that is another tenant's, the readers of the new version must be among its readers.
    pub fn new(
        artifact_id: String,
        owner: String,
        name: String,
        created_by: String,
        backend: models::NodeBackend,
        manifest_digest: String,
        origin: String,
        durable_location: String,
        object_digests: Vec<String>,
        copies: Vec<models::ObjectCopyRef>,
        virtual_size: u64,
    ) -> StoreTemplateRegistration {
        StoreTemplateRegistration {
            runtime: None,
            artifact_id,
            owner,
            name,
            created_by,
            backend,
            manifest_digest,
            origin,
            durable_location,
            object_digests,
            copies,
            lower_manifests: None,
            virtual_size,
            grants: None,
            start: None,
            startup: None,
            mount_slots: None,
            scratch_disks: None,
            verified: None,
            source_artifact_id: None,
            tools_release: None,
        }
    }
}
