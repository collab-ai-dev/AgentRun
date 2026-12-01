// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NetworkPolicyAudit : What the node records of each flow and DNS query the policy judges. A sandbox's flows are recorded at the highest level any of its policies names. none records nothing. metadata records each decision and each flow's end: the sandbox, the destination, the decision, the bytes and the time, never a payload. full adds the names of an HTTP request's headers. A node that keeps no audit stream refuses a sandbox whose policy asks for one.
/// What the node records of each flow and DNS query the policy judges. A sandbox's flows are recorded at the highest level any of its policies names. none records nothing. metadata records each decision and each flow's end: the sandbox, the destination, the decision, the bytes and the time, never a payload. full adds the names of an HTTP request's headers. A node that keeps no audit stream refuses a sandbox whose policy asks for one.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkPolicyAudit {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "metadata")]
    Metadata,
    #[serde(rename = "full")]
    Full,
}

impl std::fmt::Display for NetworkPolicyAudit {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::None => write!(f, "none"),
            Self::Metadata => write!(f, "metadata"),
            Self::Full => write!(f, "full"),
        }
    }
}

impl Default for NetworkPolicyAudit {
    fn default() -> NetworkPolicyAudit {
        Self::None
    }
}
