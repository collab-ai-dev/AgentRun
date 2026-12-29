// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeDiskVersionRequest {
    /// At most 16 labels; a name and a value are each at most 128 characters.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    /// No rule drops the version.
    #[serde(rename = "keep", skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    /// Asks for a copy that outlives the node; the version is `uploading` until it is made.
    #[serde(rename = "durable", skip_serializing_if = "Option::is_none")]
    pub durable: Option<bool>,
    /// The version ends this many seconds after it was taken.
    #[serde(rename = "expires_after_secs", skip_serializing_if = "Option::is_none")]
    pub expires_after_secs: Option<u64>,
    /// The version holds the root disk too. Only for a sandbox created with `disk_versions.root`; such a version is never durable.
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<bool>,
}

impl TakeDiskVersionRequest {
    pub fn new() -> TakeDiskVersionRequest {
        TakeDiskVersionRequest {
            labels: None,
            keep: None,
            durable: None,
            expires_after_secs: None,
            root: None,
        }
    }
}
