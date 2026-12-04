// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ServedFrom {
    #[serde(rename = "warm")]
    Warm,
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "template")]
    Template,
}

impl std::fmt::Display for ServedFrom {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Warm => write!(f, "warm"),
            Self::Snapshot => write!(f, "snapshot"),
            Self::Template => write!(f, "template"),
        }
    }
}

impl Default for ServedFrom {
    fn default() -> ServedFrom {
        Self::Warm
    }
}
