// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollbackRequest {
    #[serde(rename = "snapshot_id")]
    pub snapshot_id: String,
    #[serde(rename = "remote_memory", skip_serializing_if = "Option::is_none")]
    pub remote_memory: Option<Vec<models::RemoteMemoryBackend>>,
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<Vec<models::RootfsRealization>>,
}

impl RollbackRequest {
    pub fn new(snapshot_id: String) -> RollbackRequest {
        RollbackRequest {
            snapshot_id,
            remote_memory: None,
            root: None,
        }
    }
}
