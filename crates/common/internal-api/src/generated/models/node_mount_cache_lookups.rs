// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NodeMountCacheLookups : Which lookups a cached live mount keeps: every one, a failed one too (all), or only those of a name that exists (positive).
/// Which lookups a cached live mount keeps: every one, a failed one too (all), or only those of a name that exists (positive).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMountCacheLookups {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "positive")]
    Positive,
}

impl std::fmt::Display for NodeMountCacheLookups {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::All => write!(f, "all"),
            Self::Positive => write!(f, "positive"),
        }
    }
}

impl Default for NodeMountCacheLookups {
    fn default() -> NodeMountCacheLookups {
        Self::All
    }
}
