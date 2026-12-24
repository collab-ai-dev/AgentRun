// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReapLease {
    #[serde(rename = "cell_id")]
    pub cell_id: String,
    /// Whether the tenure is the caller's. The rest of the answer is of whoever holds it.
    #[serde(rename = "granted")]
    pub granted: bool,
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
    #[serde(rename = "observer_resumed_at")]
    pub observer_resumed_at: i64,
}

impl ReapLease {
    pub fn new(
        cell_id: String,
        granted: bool,
        holder: String,
        fence: u64,
        lease_until: i64,
        observer_resumed_at: i64,
    ) -> ReapLease {
        ReapLease {
            cell_id,
            granted,
            holder,
            fence,
            lease_until,
            observer_resumed_at,
        }
    }
}
