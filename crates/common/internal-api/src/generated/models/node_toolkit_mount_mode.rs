// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeToolkitMountMode {
    #[serde(rename = "ro")]
    Ro,
    #[serde(rename = "rw")]
    Rw,
}

impl std::fmt::Display for NodeToolkitMountMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ro => write!(f, "ro"),
            Self::Rw => write!(f, "rw"),
        }
    }
}

impl Default for NodeToolkitMountMode {
    fn default() -> NodeToolkitMountMode {
        Self::Ro
    }
}
