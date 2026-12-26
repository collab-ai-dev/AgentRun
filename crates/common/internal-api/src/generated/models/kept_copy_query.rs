// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptCopyQuery {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
}

impl KeptCopyQuery {
    pub fn new(sandbox_id: String, artifact_id: String) -> KeptCopyQuery {
        KeptCopyQuery {
            sandbox_id,
            artifact_id,
        }
    }
}
