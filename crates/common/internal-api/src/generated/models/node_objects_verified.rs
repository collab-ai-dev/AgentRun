// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeObjectsVerified {
    /// The names whose copy holds their bytes. A copy that is not there, or holds others, is left out.
    #[serde(rename = "verified")]
    pub verified: Vec<String>,
}

impl NodeObjectsVerified {
    pub fn new(verified: Vec<String>) -> NodeObjectsVerified {
        NodeObjectsVerified { verified }
    }
}
