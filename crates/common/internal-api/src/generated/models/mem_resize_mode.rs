// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MemResizeMode {
    #[serde(rename = "grow")]
    Grow,
    #[serde(rename = "grow_and_shrink")]
    GrowAndShrink,
}

impl std::fmt::Display for MemResizeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Grow => write!(f, "grow"),
            Self::GrowAndShrink => write!(f, "grow_and_shrink"),
        }
    }
}

impl Default for MemResizeMode {
    fn default() -> MemResizeMode {
        Self::Grow
    }
}
