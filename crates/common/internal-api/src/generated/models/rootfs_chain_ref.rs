// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootfsChainRef {
    #[serde(rename = "document_digest")]
    pub document_digest: String,
}

impl RootfsChainRef {
    pub fn new(document_digest: String) -> RootfsChainRef {
        RootfsChainRef { document_digest }
    }
}
