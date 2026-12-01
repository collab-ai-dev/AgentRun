// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkPolicySyncMode {
    #[serde(rename = "baseline")]
    Baseline,
    #[serde(rename = "changes")]
    Changes,
}

impl std::fmt::Display for NetworkPolicySyncMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Baseline => write!(f, "baseline"),
            Self::Changes => write!(f, "changes"),
        }
    }
}

impl Default for NetworkPolicySyncMode {
    fn default() -> NetworkPolicySyncMode {
        Self::Baseline
    }
}
