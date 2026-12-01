// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArchiveTarget {
    #[serde(rename = "object_storage")]
    ObjectStorage,
    #[serde(rename = "none")]
    None,
}

impl std::fmt::Display for ArchiveTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::ObjectStorage => write!(f, "object_storage"),
            Self::None => write!(f, "none"),
        }
    }
}

impl Default for ArchiveTarget {
    fn default() -> ArchiveTarget {
        Self::ObjectStorage
    }
}
