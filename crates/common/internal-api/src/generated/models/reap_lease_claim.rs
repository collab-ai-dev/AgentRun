// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReapLeaseClaim {
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "lease_ttl_secs")]
    pub lease_ttl_secs: u64,
    /// The holder gives the tenure back: its lease ends now, and the next claim starts a tenure. The answer grants nothing; of a tenure that another one holds, nothing changes.
    #[serde(rename = "release", skip_serializing_if = "Option::is_none")]
    pub release: Option<bool>,
}

impl ReapLeaseClaim {
    pub fn new(holder: String, lease_ttl_secs: u64) -> ReapLeaseClaim {
        ReapLeaseClaim {
            holder,
            lease_ttl_secs,
            release: None,
        }
    }
}
