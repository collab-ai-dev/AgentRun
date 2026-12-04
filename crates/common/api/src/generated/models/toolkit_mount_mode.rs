// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ToolkitMountMode {
    #[serde(rename = "ro")]
    Ro,
    #[serde(rename = "rw")]
    Rw,
}

impl std::fmt::Display for ToolkitMountMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ro => write!(f, "ro"),
            Self::Rw => write!(f, "rw"),
        }
    }
}

impl Default for ToolkitMountMode {
    fn default() -> ToolkitMountMode {
        Self::Ro
    }
}
