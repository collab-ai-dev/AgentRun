// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskAtime {
    #[serde(rename = "noatime")]
    Noatime,
    #[serde(rename = "relatime")]
    Relatime,
}

impl std::fmt::Display for DiskAtime {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Noatime => write!(f, "noatime"),
            Self::Relatime => write!(f, "relatime"),
        }
    }
}

impl Default for DiskAtime {
    fn default() -> DiskAtime {
        Self::Noatime
    }
}
