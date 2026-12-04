// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnationPurgeRequest {
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "deleted")]
    pub deleted: bool,
}

impl CondemnationPurgeRequest {
    pub fn new(holder: String, fence: u64, deleted: bool) -> CondemnationPurgeRequest {
        CondemnationPurgeRequest {
            holder,
            fence,
            deleted,
        }
    }
}
