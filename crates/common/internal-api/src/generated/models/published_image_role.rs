// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum PublishedImageRole {
    #[serde(rename = "disk")]
    Disk,
    #[serde(rename = "upper")]
    Upper,
    #[serde(rename = "lower")]
    Lower,
    #[serde(rename = "metadata")]
    Metadata,
}

impl std::fmt::Display for PublishedImageRole {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Disk => write!(f, "disk"),
            Self::Upper => write!(f, "upper"),
            Self::Lower => write!(f, "lower"),
            Self::Metadata => write!(f, "metadata"),
        }
    }
}

impl Default for PublishedImageRole {
    fn default() -> PublishedImageRole {
        Self::Disk
    }
}
