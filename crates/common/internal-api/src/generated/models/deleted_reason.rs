// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DeletedReason {
    #[serde(rename = "killed")]
    Killed,
    #[serde(rename = "expired")]
    Expired,
}

impl std::fmt::Display for DeletedReason {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Killed => write!(f, "killed"),
            Self::Expired => write!(f, "expired"),
        }
    }
}

impl Default for DeletedReason {
    fn default() -> DeletedReason {
        Self::Killed
    }
}
