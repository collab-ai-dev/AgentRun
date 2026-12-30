// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionObject : One object of a durable disk version, its document or a layer.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionObject {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "bytes")]
    pub bytes: u64,
    /// One upload of an object: the suffix of its key on the origin.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// In a commit: the upload stored the copy and reuses none that was present.
    #[serde(rename = "new", skip_serializing_if = "Option::is_none")]
    pub new: Option<bool>,
}

impl DiskVersionObject {
    /// One object of a durable disk version, its document or a layer.
    pub fn new(name: String, bytes: u64) -> DiskVersionObject {
        DiskVersionObject {
            name,
            bytes,
            copy: None,
            new: None,
        }
    }
}
