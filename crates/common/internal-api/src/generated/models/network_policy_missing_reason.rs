// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NetworkPolicyMissingReason : `unknown`: the tenant has no such version. `revoked`: it had it, and nothing may use it any more.
/// `unknown`: the tenant has no such version. `revoked`: it had it, and nothing may use it any more.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkPolicyMissingReason {
    #[serde(rename = "unknown")]
    Unknown,
    #[serde(rename = "revoked")]
    Revoked,
}

impl std::fmt::Display for NetworkPolicyMissingReason {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Unknown => write!(f, "unknown"),
            Self::Revoked => write!(f, "revoked"),
        }
    }
}

impl Default for NetworkPolicyMissingReason {
    fn default() -> NetworkPolicyMissingReason {
        Self::Unknown
    }
}
