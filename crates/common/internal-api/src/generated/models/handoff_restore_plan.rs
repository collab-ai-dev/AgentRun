// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRestorePlan {
    #[serde(rename = "operation_digest")]
    pub operation_digest: String,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "network_authority")]
    pub network_authority: models::NodeNetworkAuthority,
    /// How long after a pause of its own the node archives the sandbox: 0 at once, absent never.
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    #[serde(rename = "archive_target")]
    pub archive_target: models::ArchiveTarget,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
}

impl HandoffRestorePlan {
    pub fn new(
        operation_digest: String,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        network_authority: models::NodeNetworkAuthority,
        archive_target: models::ArchiveTarget,
    ) -> HandoffRestorePlan {
        HandoffRestorePlan {
            operation_digest,
            remote_memory,
            rootfs,
            network_authority,
            archive_after_secs: None,
            archive_target,
            replica_period_secs: None,
            diagnostics: None,
        }
    }
}
