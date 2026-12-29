// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionExpiryPlace {
    #[serde(rename = "expires_at_ms")]
    pub expires_at_ms: u64,
    #[serde(rename = "version")]
    pub version: String,
}

impl DiskVersionExpiryPlace {
    pub fn new(expires_at_ms: u64, version: String) -> DiskVersionExpiryPlace {
        DiskVersionExpiryPlace {
            expires_at_ms,
            version,
        }
    }
}
