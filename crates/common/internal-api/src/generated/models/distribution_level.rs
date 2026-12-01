// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DistributionLevel {
    #[serde(rename = "head")]
    Head,
    #[serde(rename = "hot")]
    Hot,
    #[serde(rename = "disk")]
    Disk,
    #[serde(rename = "full")]
    Full,
}

impl std::fmt::Display for DistributionLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Head => write!(f, "head"),
            Self::Hot => write!(f, "hot"),
            Self::Disk => write!(f, "disk"),
            Self::Full => write!(f, "full"),
        }
    }
}

impl Default for DistributionLevel {
    fn default() -> DistributionLevel {
        Self::Head
    }
}
