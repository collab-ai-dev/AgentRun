// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreTemplateRecord {
    #[serde(rename = "runtime", skip_serializing_if = "Option::is_none")]
    pub runtime: Option<models::TemplateRuntime>,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "owner")]
    pub owner: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "version")]
    pub version: u64,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "origin")]
    pub origin: String,
    /// The version's durable location as its registration recorded it: the copy of its root.
    #[serde(rename = "durable_location", skip_serializing_if = "Option::is_none")]
    pub durable_location: Option<String>,
    /// The copy of every object the version's manifests name, as its registration bound it.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    /// The manifests of the images the template's root names (its layers and its image of metadata), as its registration carried them; handed to each node that starts the version.
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<std::collections::HashMap<String, serde_json::Value>>>,
    #[serde(rename = "virtual_size")]
    pub virtual_size: u64,
    #[serde(rename = "distribution", deserialize_with = "Option::deserialize")]
    pub distribution: Option<models::DistributionLevel>,
    #[serde(rename = "flat_disk")]
    pub flat_disk: bool,
    #[serde(rename = "flat_memory")]
    pub flat_memory: bool,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "created")]
    pub created: bool,
    #[serde(rename = "start", deserialize_with = "Option::deserialize")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "startups")]
    pub startups: Vec<models::TemplateStartup>,
    #[serde(rename = "startup_artifacts")]
    pub startup_artifacts: Vec<models::InternalArtifactRecord>,
    #[serde(rename = "mount_slots", skip_serializing_if = "Option::is_none")]
    pub mount_slots: Option<Vec<models::TemplateMountSlot>>,
    /// The scratch disks that the version declares.
    #[serde(rename = "scratch_disks", skip_serializing_if = "Option::is_none")]
    pub scratch_disks: Option<Vec<models::TemplateScratchDisk>>,
    #[serde(rename = "tools", skip_serializing_if = "Option::is_none")]
    pub tools: Option<models::TemplateTools>,
}

impl StoreTemplateRecord {
    pub fn new(
        artifact_id: String,
        owner: String,
        name: String,
        version: u64,
        backend: models::NodeBackend,
        manifest_digest: String,
        origin: String,
        virtual_size: u64,
        distribution: Option<models::DistributionLevel>,
        flat_disk: bool,
        flat_memory: bool,
        created_at: i64,
        created: bool,
        start: Option<models::TemplateStart>,
        startups: Vec<models::TemplateStartup>,
        startup_artifacts: Vec<models::InternalArtifactRecord>,
    ) -> StoreTemplateRecord {
        StoreTemplateRecord {
            runtime: None,
            artifact_id,
            owner,
            name,
            version,
            backend,
            manifest_digest,
            origin,
            durable_location: None,
            copies: None,
            lower_manifests: None,
            virtual_size,
            distribution,
            flat_disk,
            flat_memory,
            created_at,
            created,
            start,
            startups,
            startup_artifacts,
            mount_slots: None,
            scratch_disks: None,
            tools: None,
        }
    }
}
