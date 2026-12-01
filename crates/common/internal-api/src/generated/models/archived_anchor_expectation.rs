// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedAnchorExpectation {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
}

impl ArchivedAnchorExpectation {
    pub fn new(kind: Kind, artifact_id: String, tenancy: String) -> ArchivedAnchorExpectation {
        ArchivedAnchorExpectation {
            kind,
            artifact_id,
            tenancy,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "archived")]
    Archived,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Archived
    }
}
