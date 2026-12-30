// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmendDiskVersionRequest {
    /// At most 16 labels; a name and a value are each at most 128 characters.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    /// True: no rule drops the version. Its end time and a delete still do.
    #[serde(rename = "keep", skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    /// True asks for a copy that outlives the node. False is refused: a durable version ends by a delete or its end time.
    #[serde(rename = "durable", skip_serializing_if = "Option::is_none")]
    pub durable: Option<bool>,
    /// The version ends this many seconds after the call; 0 takes its end time away.
    #[serde(rename = "expires_after_secs", skip_serializing_if = "Option::is_none")]
    pub expires_after_secs: Option<u64>,
}

impl AmendDiskVersionRequest {
    pub fn new() -> AmendDiskVersionRequest {
        AmendDiskVersionRequest {
            labels: None,
            keep: None,
            durable: None,
            expires_after_secs: None,
        }
    }
}
