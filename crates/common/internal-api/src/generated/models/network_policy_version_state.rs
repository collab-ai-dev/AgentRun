// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkPolicyVersionState {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "retired")]
    Retired,
    #[serde(rename = "revoked")]
    Revoked,
}

impl std::fmt::Display for NetworkPolicyVersionState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Active => write!(f, "active"),
            Self::Retired => write!(f, "retired"),
            Self::Revoked => write!(f, "revoked"),
        }
    }
}

impl Default for NetworkPolicyVersionState {
    fn default() -> NetworkPolicyVersionState {
        Self::Active
    }
}
