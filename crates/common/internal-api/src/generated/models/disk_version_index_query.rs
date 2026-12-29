// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionIndexQuery {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "sandbox_id", skip_serializing_if = "Option::is_none")]
    pub sandbox_id: Option<String>,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "state", skip_serializing_if = "Option::is_none")]
    pub state: Option<models::DiskVersionState>,
    #[serde(rename = "taken_from_ms", skip_serializing_if = "Option::is_none")]
    pub taken_from_ms: Option<u64>,
    #[serde(rename = "taken_before_ms", skip_serializing_if = "Option::is_none")]
    pub taken_before_ms: Option<u64>,
    #[serde(rename = "after", skip_serializing_if = "Option::is_none")]
    pub after: Option<models::DiskVersionIndexPlace>,
    #[serde(rename = "limit")]
    pub limit: u32,
}

impl DiskVersionIndexQuery {
    pub fn new(tenant_id: String, limit: u32) -> DiskVersionIndexQuery {
        DiskVersionIndexQuery {
            tenant_id,
            sandbox_id: None,
            labels: None,
            state: None,
            taken_from_ms: None,
            taken_before_ms: None,
            after: None,
            limit,
        }
    }
}
