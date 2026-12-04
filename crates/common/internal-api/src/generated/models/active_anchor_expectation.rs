// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveAnchorExpectation {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
}

impl ActiveAnchorExpectation {
    pub fn new(
        kind: Kind,
        owner: models::NodeInstanceKey,
        tenancy: String,
    ) -> ActiveAnchorExpectation {
        ActiveAnchorExpectation {
            kind,
            owner,
            tenancy,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "active")]
    Active,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Active
    }
}
