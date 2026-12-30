// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TenantDiskVersion : A disk version as the index has it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TenantDiskVersion {
    #[serde(rename = "version")]
    pub version: models::DiskVersion,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "state")]
    pub state: models::DiskVersionState,
    /// When it ended; present with the state `ended`.
    #[serde(rename = "ended_at_ms", skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
}

impl TenantDiskVersion {
    /// A disk version as the index has it.
    pub fn new(
        version: models::DiskVersion,
        sandbox_id: String,
        state: models::DiskVersionState,
    ) -> TenantDiskVersion {
        TenantDiskVersion {
            version,
            sandbox_id,
            state,
            ended_at_ms: None,
        }
    }
}
