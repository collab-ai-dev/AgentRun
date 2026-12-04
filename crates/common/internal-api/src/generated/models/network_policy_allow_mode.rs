// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkPolicyAllowMode {
    #[serde(rename = "unrestricted")]
    Unrestricted,
    #[serde(rename = "none")]
    None,
    #[serde(rename = "rules")]
    Rules,
}

impl std::fmt::Display for NetworkPolicyAllowMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Unrestricted => write!(f, "unrestricted"),
            Self::None => write!(f, "none"),
            Self::Rules => write!(f, "rules"),
        }
    }
}

impl Default for NetworkPolicyAllowMode {
    fn default() -> NetworkPolicyAllowMode {
        Self::Unrestricted
    }
}
