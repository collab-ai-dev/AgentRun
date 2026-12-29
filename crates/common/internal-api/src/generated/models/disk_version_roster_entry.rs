// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRosterEntry {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    /// Of the list that the store was told last; where this process told it none, of the list as it is.
    #[serde(rename = "digest")]
    pub digest: String,
}

impl DiskVersionRosterEntry {
    pub fn new(sandbox_id: String, digest: String) -> DiskVersionRosterEntry {
        DiskVersionRosterEntry { sandbox_id, digest }
    }
}
