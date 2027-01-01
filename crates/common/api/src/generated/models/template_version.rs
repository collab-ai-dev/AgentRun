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
    /// The scratch disks that its registration declared.
    #[serde(rename = "scratch_disks")]
    pub scratch_disks: Vec<models::TemplateScratchDisk>,
    #[serde(rename = "tools_release", deserialize_with = "Option::deserialize")]
    pub tools_release: Option<String>,
    #[serde(rename = "published")]
    pub published: bool,
    #[serde(rename = "startups")]
    pub startups: Vec<models::StartupCheckpoint>,
    /// The node classes of the cell and whether a startup checkpoint of the version restores on each. Counted at the read from the nodes that take the caller's creates now; absent where this replica hears no node.
    #[serde(rename = "coverage", skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Vec<models::TemplateCoverage>>,
    /// The read-only layers under the root's own disk, the base first. Two versions that name one layer share what the origin stores of it. Empty where the root is one whole disk.
    #[serde(rename = "layers")]
    pub layers: Vec<models::TemplateLayer>,
    #[serde(rename = "disk_digest", skip_serializing_if = "Option::is_none")]
    pub disk_digest: Option<String>,
    /// The root disk's size in bytes: what each start of the version is charged at least.
    #[serde(rename = "virtual_size")]
    pub virtual_size: u64,
    #[serde(rename = "runtime", skip_serializing_if = "Option::is_none")]
    pub runtime: Option<models::TemplateRuntime>,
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
        scratch_disks: Vec<models::TemplateScratchDisk>,
        tools_release: Option<String>,
        published: bool,
        startups: Vec<models::StartupCheckpoint>,
        layers: Vec<models::TemplateLayer>,
        virtual_size: u64,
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
            scratch_disks,
            tools_release,
            published,
            startups,
            coverage: None,
            layers,
            disk_digest: None,
            virtual_size,
            runtime: None,
            created_at_ms,
        }
    }
}
