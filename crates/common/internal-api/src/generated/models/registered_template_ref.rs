// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredTemplateRef {
    #[serde(rename = "runtime", skip_serializing_if = "Option::is_none")]
    pub runtime: Option<models::TemplateRuntime>,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "origin")]
    pub origin: String,
    /// The template's durable location as the registration recorded it, `origin://<origin>/<key>`: the copy of its disk chain document (or of its disk image).
    #[serde(rename = "durable_location", skip_serializing_if = "Option::is_none")]
    pub durable_location: Option<String>,
    /// The copy of each object the template's manifests name, as its registration bound it; a pulling node reads each object at that copy; the store binds each, inserting a `present` row for a new one and refusing a reused one that is not `present`. Absent binds no copy.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    /// The manifests of the images the template's root names (its layers and its image of metadata), as its registration carried them; a node takes each by the digest its root's chain document names, and refuses a root one of whose images none of them is.
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<std::collections::HashMap<String, serde_json::Value>>>,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "startups")]
    pub startups: Vec<models::RegisteredStartupRef>,
    #[serde(rename = "level")]
    pub level: models::DistributionLevel,
    #[serde(rename = "flat_disk")]
    pub flat_disk: bool,
    #[serde(rename = "flat_memory")]
    pub flat_memory: bool,
    #[serde(rename = "tools", skip_serializing_if = "Option::is_none")]
    pub tools: Option<models::ToolsImage>,
    /// The kernels the version pins, at most one for each kind of node; a boot takes the one of its node's kind, and a restore none.
    #[serde(rename = "kernels", skip_serializing_if = "Option::is_none")]
    pub kernels: Option<Vec<models::ToolsKernel>>,
    /// The version's mount slots. A boot of the version holds a read-only placeholder at each fixed guest path; the create's own mounts arrive bound. Absent is none.
    #[serde(rename = "mount_slots", skip_serializing_if = "Option::is_none")]
    pub mount_slots: Option<Vec<models::TemplateMountSlot>>,
    /// The scratch disks that the version declares. A node that holds the version builds the base of each ahead of the creates that mount it. Absent is none.
    #[serde(rename = "scratch_disks", skip_serializing_if = "Option::is_none")]
    pub scratch_disks: Option<Vec<models::TemplateScratchDisk>>,
    #[serde(rename = "start_vm", skip_serializing_if = "Option::is_none")]
    pub start_vm: Option<models::TemplateStartVm>,
}

impl RegisteredTemplateRef {
    pub fn new(
        artifact_id: String,
        manifest_digest: String,
        origin: String,
        backend: models::NodeBackend,
        startups: Vec<models::RegisteredStartupRef>,
        level: models::DistributionLevel,
        flat_disk: bool,
        flat_memory: bool,
    ) -> RegisteredTemplateRef {
        RegisteredTemplateRef {
            runtime: None,
            artifact_id,
            manifest_digest,
            origin,
            durable_location: None,
            copies: None,
            lower_manifests: None,
            backend,
            startups,
            level,
            flat_disk,
            flat_memory,
            tools: None,
            kernels: None,
            mount_slots: None,
            scratch_disks: None,
            start_vm: None,
        }
    }
}
