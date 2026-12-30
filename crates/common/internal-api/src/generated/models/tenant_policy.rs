// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantPolicy {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "auth_epoch")]
    pub auth_epoch: u64,
    #[serde(rename = "network_ceiling", skip_serializing_if = "Option::is_none")]
    pub network_ceiling: Option<models::NetworkPolicyReference>,
    #[serde(rename = "revoked")]
    pub revoked: bool,
    #[serde(rename = "quota_mode")]
    pub quota_mode: models::QuotaMode,
    #[serde(rename = "quota_limit")]
    pub quota_limit: u64,
    #[serde(rename = "quota_margin")]
    pub quota_margin: u64,
    #[serde(rename = "redis_degrade")]
    pub redis_degrade: models::RedisDegradeMode,
    #[serde(rename = "local_bucket_capacity")]
    pub local_bucket_capacity: u64,
    #[serde(rename = "local_refill_per_second")]
    pub local_refill_per_second: f64,
    #[serde(rename = "archive_target")]
    pub archive_target: models::ArchiveTarget,
    #[serde(rename = "archive_after_secs")]
    pub archive_after_secs: u64,
    #[serde(rename = "artifact_sharing")]
    pub artifact_sharing: models::ArtifactSharing,
    #[serde(rename = "fork_max")]
    pub fork_max: u32,
    #[serde(rename = "sandbox_vcpus_max")]
    pub sandbox_vcpus_max: u32,
    #[serde(rename = "sandbox_mem_mib_max")]
    pub sandbox_mem_mib_max: u64,
    #[serde(rename = "default_class")]
    pub default_class: models::SandboxClass,
    #[serde(rename = "max_class")]
    pub max_class: models::SandboxClass,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "virt")]
    pub virt: models::TenantVirt,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    /// The most GiB that the data disk of a sandbox and the space of its disk versions take together; 0 lets the tenant have neither. Absent: 64.
    #[serde(rename = "data_disk_gib_max", skip_serializing_if = "Option::is_none")]
    pub data_disk_gib_max: Option<u64>,
    /// The newest this many disk versions stay, where a create's rules name neither a count nor a time; 0 fills in none. Absent: 100.
    #[serde(
        rename = "disk_version_keep_last_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub disk_version_keep_last_count: Option<u64>,
    /// The most GiB that the distinct objects of the tenant's durable disk versions take at the origin; 0 lets the tenant have none. Absent: 1024.
    #[serde(
        rename = "durable_disk_version_gib_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub durable_disk_version_gib_max: Option<u64>,
    /// The most durable disk versions of the tenant; 0 lets it have none. Absent: 10000.
    #[serde(
        rename = "durable_disk_version_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub durable_disk_version_max: Option<u64>,
    /// The operator's version of the tenant's settings. The store refuses a lower one, and other settings under the same one. Absent, the last write wins within one `auth_epoch`.
    #[serde(rename = "config_revision", skip_serializing_if = "Option::is_none")]
    pub config_revision: Option<u64>,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl TenantPolicy {
    pub fn new(
        tenant_id: String,
        auth_epoch: u64,
        revoked: bool,
        quota_mode: models::QuotaMode,
        quota_limit: u64,
        quota_margin: u64,
        redis_degrade: models::RedisDegradeMode,
        local_bucket_capacity: u64,
        local_refill_per_second: f64,
        archive_target: models::ArchiveTarget,
        archive_after_secs: u64,
        artifact_sharing: models::ArtifactSharing,
        fork_max: u32,
        sandbox_vcpus_max: u32,
        sandbox_mem_mib_max: u64,
        default_class: models::SandboxClass,
        max_class: models::SandboxClass,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        virt: models::TenantVirt,
        updated_at: i64,
    ) -> TenantPolicy {
        TenantPolicy {
            tenant_id,
            auth_epoch,
            network_ceiling: None,
            revoked,
            quota_mode,
            quota_limit,
            quota_margin,
            redis_degrade,
            local_bucket_capacity,
            local_refill_per_second,
            archive_target,
            archive_after_secs,
            artifact_sharing,
            fork_max,
            sandbox_vcpus_max,
            sandbox_mem_mib_max,
            default_class,
            max_class,
            remote_memory,
            rootfs,
            virt,
            replica_period_secs: None,
            data_disk_gib_max: None,
            disk_version_keep_last_count: None,
            durable_disk_version_gib_max: None,
            durable_disk_version_max: None,
            config_revision: None,
            updated_at,
        }
    }
}
