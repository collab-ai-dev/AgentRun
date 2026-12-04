// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnchorExpectation {
    AbsentAnchorExpectation(models::AbsentAnchorExpectation),
    ArchivedAnchorExpectation(models::ArchivedAnchorExpectation),
    ActiveAnchorExpectation(models::ActiveAnchorExpectation),
    PendingAnchorExpectation(models::PendingAnchorExpectation),
}

impl Default for AnchorExpectation {
    fn default() -> Self {
        Self::AbsentAnchorExpectation(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "pending")]
    Pending,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Pending
    }
}
