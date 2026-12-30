// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersion {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "sequence")]
    pub sequence: u64,
    #[serde(rename = "taken_at_ms")]
    pub taken_at_ms: u64,
    #[serde(rename = "data_disk_bytes", skip_serializing_if = "Option::is_none")]
    pub data_disk_bytes: Option<u64>,
    #[serde(rename = "root_disk_bytes", skip_serializing_if = "Option::is_none")]
    pub root_disk_bytes: Option<u64>,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "keep")]
    pub keep: bool,
    #[serde(rename = "durability")]
    pub durability: models::DiskVersionDurability,
    #[serde(rename = "expires_at_ms", skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    #[serde(rename = "upload_refused", skip_serializing_if = "Option::is_none")]
    pub upload_refused: Option<models::DiskVersionUploadRefused>,
    /// How often its node changed its labels, its mark or its end time; absent: never. Of two answers about one version the one with the higher count is the later one. No tenant is told it.
    #[serde(rename = "amendments", skip_serializing_if = "Option::is_none")]
    pub amendments: Option<u64>,
}

impl DiskVersion {
    pub fn new(
        id: String,
        sequence: u64,
        taken_at_ms: u64,
        labels: std::collections::HashMap<String, String>,
        keep: bool,
        durability: models::DiskVersionDurability,
    ) -> DiskVersion {
        DiskVersion {
            id,
            sequence,
            taken_at_ms,
            data_disk_bytes: None,
            root_disk_bytes: None,
            labels,
            keep,
            durability,
            expires_at_ms: None,
            upload_refused: None,
            amendments: None,
        }
    }
}
