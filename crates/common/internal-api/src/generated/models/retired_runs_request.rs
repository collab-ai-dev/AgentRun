// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredRunsRequest {
    #[serde(rename = "cell_id")]
    pub cell_id: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "after", skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

impl RetiredRunsRequest {
    pub fn new(cell_id: String, fence: u64) -> RetiredRunsRequest {
        RetiredRunsRequest {
            cell_id,
            fence,
            after: None,
        }
    }
}
