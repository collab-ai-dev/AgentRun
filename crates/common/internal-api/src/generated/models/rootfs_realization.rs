// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum RootfsRealization {
    #[serde(rename = "served")]
    Served,
    #[serde(rename = "assembled")]
    Assembled,
}

impl std::fmt::Display for RootfsRealization {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Served => write!(f, "served"),
            Self::Assembled => write!(f, "assembled"),
        }
    }
}

impl Default for RootfsRealization {
    fn default() -> RootfsRealization {
        Self::Served
    }
}
