// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Disposition {
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "not_applied")]
    NotApplied,
    #[serde(rename = "gone")]
    Gone,
    #[serde(rename = "indeterminate")]
    Indeterminate,
}

impl std::fmt::Display for Disposition {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Applied => write!(f, "applied"),
            Self::NotApplied => write!(f, "not_applied"),
            Self::Gone => write!(f, "gone"),
            Self::Indeterminate => write!(f, "indeterminate"),
        }
    }
}

impl Default for Disposition {
    fn default() -> Disposition {
        Self::Applied
    }
}
