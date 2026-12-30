// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskVersion {
    /// The ID of a disk version: its sandbox's ID and a UUID of its own. One spelling.
    #[serde(rename = "id")]
    pub id: String,
    /// The place of the version among those of its sandbox. A number is never given twice.
    #[serde(rename = "sequence")]
    pub sequence: u64,
    #[serde(rename = "taken_at_ms")]
    pub taken_at_ms: u64,
    /// The size of the data disk in the version; absent where it has none.
    #[serde(rename = "data_disk_bytes", skip_serializing_if = "Option::is_none")]
    pub data_disk_bytes: Option<u64>,
    /// The size of the root disk in the version; absent where it has none.
    #[serde(rename = "root_disk_bytes", skip_serializing_if = "Option::is_none")]
    pub root_disk_bytes: Option<u64>,
    /// At most 16 labels; a name and a value are each at most 128 characters.
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "keep")]
    pub keep: bool,
    #[serde(rename = "durability")]
    pub durability: models::DiskVersionDurability,
    /// From this time on the version is not there.
    #[serde(rename = "expires_at_ms", skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    #[serde(rename = "upload_refused", skip_serializing_if = "Option::is_none")]
    pub upload_refused: Option<models::DiskVersionUploadRefused>,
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
        }
    }
}
