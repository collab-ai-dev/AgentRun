// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeTakeOutcome {
    #[serde(rename = "taken")]
    Taken,
    #[serde(rename = "no_warm")]
    NoWarm,
    #[serde(rename = "rejected")]
    Rejected,
}

impl std::fmt::Display for NodeTakeOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Taken => write!(f, "taken"),
            Self::NoWarm => write!(f, "no_warm"),
            Self::Rejected => write!(f, "rejected"),
        }
    }
}

impl Default for NodeTakeOutcome {
    fn default() -> NodeTakeOutcome {
        Self::Taken
    }
}
