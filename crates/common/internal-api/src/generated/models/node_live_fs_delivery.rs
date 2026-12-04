// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeLiveFsDelivery {
    #[serde(rename = "nfs")]
    Nfs,
}

impl std::fmt::Display for NodeLiveFsDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Nfs => write!(f, "nfs"),
        }
    }
}

impl Default for NodeLiveFsDelivery {
    fn default() -> NodeLiveFsDelivery {
        Self::Nfs
    }
}
