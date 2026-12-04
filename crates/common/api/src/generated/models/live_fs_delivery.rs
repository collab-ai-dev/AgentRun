// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum LiveFsDelivery {
    #[serde(rename = "nfs")]
    Nfs,
}

impl std::fmt::Display for LiveFsDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Nfs => write!(f, "nfs"),
        }
    }
}

impl Default for LiveFsDelivery {
    fn default() -> LiveFsDelivery {
        Self::Nfs
    }
}
