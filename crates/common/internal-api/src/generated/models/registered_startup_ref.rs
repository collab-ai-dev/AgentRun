// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredStartupRef {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "compatibility_fingerprint")]
    pub compatibility_fingerprint: String,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "boot_fingerprint")]
    pub boot_fingerprint: String,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    #[serde(rename = "ready_revision")]
    pub ready_revision: u64,
    #[serde(rename = "object_url")]
    pub object_url: String,
    #[serde(rename = "memory_chain", skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", skip_serializing_if = "Option::is_none")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
}

impl RegisteredStartupRef {
    pub fn new(
        artifact_id: String,
        manifest_digest: String,
        compatibility_fingerprint: String,
        cpu_template: String,
        restore_format: models::RestoreFormat,
        agent_wire: String,
        boot_fingerprint: String,
        vcpus: u32,
        mem_mib: u64,
        disk_mib: u64,
        ready_revision: u64,
        object_url: String,
    ) -> RegisteredStartupRef {
        RegisteredStartupRef {
            artifact_id,
            manifest_digest,
            compatibility_fingerprint,
            cpu_template,
            restore_format,
            agent_wire,
            boot_fingerprint,
            vcpus,
            mem_mib,
            disk_mib,
            ready_revision,
            object_url,
            memory_chain: None,
            rootfs_chain: None,
        }
    }
}
