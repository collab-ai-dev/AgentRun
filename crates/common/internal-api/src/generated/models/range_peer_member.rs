// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// RangePeerMember : An authenticated node incarnation and its transport key in the trusted cluster. This authorizes peer reads without per-artifact capabilities until expiry.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangePeerMember {
    #[serde(rename = "identity")]
    pub identity: models::ArtifactProviderIdentity,
    #[serde(rename = "expires_at_unix_seconds")]
    pub expires_at_unix_seconds: u64,
}

impl RangePeerMember {
    /// An authenticated node incarnation and its transport key in the trusted cluster. This authorizes peer reads without per-artifact capabilities until expiry.
    pub fn new(
        identity: models::ArtifactProviderIdentity,
        expires_at_unix_seconds: u64,
    ) -> RangePeerMember {
        RangePeerMember {
            identity,
            expires_at_unix_seconds,
        }
    }
}
