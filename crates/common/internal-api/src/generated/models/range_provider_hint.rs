// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeProviderHint {
    #[serde(rename = "identity")]
    pub identity: models::ArtifactProviderIdentity,
    #[serde(rename = "direct_addresses")]
    pub direct_addresses: Vec<String>,
    #[serde(rename = "generation")]
    pub generation: String,
    #[serde(rename = "sequence")]
    pub sequence: String,
    #[serde(rename = "available_read_permits")]
    pub available_read_permits: u64,
    #[serde(rename = "available_buffer_bytes")]
    pub available_buffer_bytes: u64,
    #[serde(rename = "expires_at_unix_seconds")]
    pub expires_at_unix_seconds: u64,
}

impl RangeProviderHint {
    pub fn new(
        identity: models::ArtifactProviderIdentity,
        direct_addresses: Vec<String>,
        generation: String,
        sequence: String,
        available_read_permits: u64,
        available_buffer_bytes: u64,
        expires_at_unix_seconds: u64,
    ) -> RangeProviderHint {
        RangeProviderHint {
            identity,
            direct_addresses,
            generation,
            sequence,
            available_read_permits,
            available_buffer_bytes,
            expires_at_unix_seconds,
        }
    }
}
