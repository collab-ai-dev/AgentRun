// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// MountCacheLookups : Which lookups a cached live mount keeps: every one, a failed one too (all), or only those of a name that exists (positive), so a name another writer adds is seen at once.
/// Which lookups a cached live mount keeps: every one, a failed one too (all), or only those of a name that exists (positive), so a name another writer adds is seen at once.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MountCacheLookups {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "positive")]
    Positive,
}

impl std::fmt::Display for MountCacheLookups {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::All => write!(f, "all"),
            Self::Positive => write!(f, "positive"),
        }
    }
}

impl Default for MountCacheLookups {
    fn default() -> MountCacheLookups {
        Self::All
    }
}
