// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// UpdateEnvironmentRequest : User defaults; names and values total at most 131072 UTF-8 bytes. NUL and reserved platform names are refused.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateEnvironmentRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "expected_epoch")]
    pub expected_epoch: String,
    #[serde(rename = "expected_revision")]
    pub expected_revision: u64,
    #[serde(rename = "mode")]
    pub mode: models::EnvironmentUpdateMode,
    #[serde(rename = "env")]
    pub env: std::collections::HashMap<String, String>,
    #[serde(rename = "remove")]
    pub remove: Vec<String>,
    #[serde(rename = "reader_gid", skip_serializing_if = "Option::is_none")]
    pub reader_gid: Option<u64>,
}

impl std::fmt::Debug for UpdateEnvironmentRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateEnvironmentRequest")
            .field("operation_id", &self.operation_id)
            .field("expected_epoch", &self.expected_epoch)
            .field("expected_revision", &self.expected_revision)
            .field("mode", &self.mode)
            .field("env", &"(secret)")
            .field("remove", &self.remove)
            .field("reader_gid", &self.reader_gid)
            .finish()
    }
}

impl UpdateEnvironmentRequest {
    /// User defaults; names and values total at most 131072 UTF-8 bytes. NUL and reserved platform names are refused.
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        expected_epoch: String,
        expected_revision: u64,
        mode: models::EnvironmentUpdateMode,
        env: std::collections::HashMap<String, String>,
        remove: Vec<String>,
    ) -> UpdateEnvironmentRequest {
        UpdateEnvironmentRequest {
            operation_id,
            expected_epoch,
            expected_revision,
            mode,
            env,
            remove,
            reader_gid: None,
        }
    }
}
