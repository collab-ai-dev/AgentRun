// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushedToolkit {
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
}

impl PushedToolkit {
    pub fn new(digest: String, size_bytes: u64) -> PushedToolkit {
        PushedToolkit { digest, size_bytes }
    }
}
