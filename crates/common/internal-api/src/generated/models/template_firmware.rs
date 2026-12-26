// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateFirmware {
    #[serde(rename = "sha256")]
    pub sha256: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
}

impl TemplateFirmware {
    pub fn new(sha256: String, size_bytes: u64) -> TemplateFirmware {
        TemplateFirmware { sha256, size_bytes }
    }
}
