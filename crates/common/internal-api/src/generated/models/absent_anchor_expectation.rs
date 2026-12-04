// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbsentAnchorExpectation {
    #[serde(rename = "kind")]
    pub kind: Kind,
}

impl AbsentAnchorExpectation {
    pub fn new(kind: Kind) -> AbsentAnchorExpectation {
        AbsentAnchorExpectation { kind }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "absent")]
    Absent,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Absent
    }
}
