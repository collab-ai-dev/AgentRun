// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum RestoreExpiry {
    #[serde(rename = "fresh")]
    Fresh,
    #[serde(rename = "inherited")]
    Inherited,
}

impl std::fmt::Display for RestoreExpiry {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Fresh => write!(f, "fresh"),
            Self::Inherited => write!(f, "inherited"),
        }
    }
}

impl Default for RestoreExpiry {
    fn default() -> RestoreExpiry {
        Self::Fresh
    }
}
