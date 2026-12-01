// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// Snapshot : A checkpoint the tenant may read.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "state")]
    pub state: models::ArtifactState,
    /// The sandbox it was captured from.
    #[serde(rename = "sandbox_id", deserialize_with = "Option::deserialize")]
    pub sandbox_id: Option<String>,
    #[serde(rename = "vcpus", deserialize_with = "Option::deserialize")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", deserialize_with = "Option::deserialize")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "disk_mib", deserialize_with = "Option::deserialize")]
    pub disk_mib: Option<u64>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
    #[serde(rename = "updated_at_ms")]
    pub updated_at_ms: u64,
}

impl Snapshot {
    /// A checkpoint the tenant may read.
    pub fn new(
        artifact_id: String,
        tenant_id: String,
        state: models::ArtifactState,
        sandbox_id: Option<String>,
        vcpus: Option<u32>,
        mem_mib: Option<u64>,
        disk_mib: Option<u64>,
        created_at_ms: u64,
        updated_at_ms: u64,
    ) -> Snapshot {
        Snapshot {
            artifact_id,
            tenant_id,
            state,
            sandbox_id,
            vcpus,
            mem_mib,
            disk_mib,
            created_at_ms,
            updated_at_ms,
        }
    }
}
