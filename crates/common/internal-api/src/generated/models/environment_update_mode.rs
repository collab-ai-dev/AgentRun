// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum EnvironmentUpdateMode {
    #[serde(rename = "replace")]
    Replace,
    #[serde(rename = "patch")]
    Patch,
}

impl std::fmt::Display for EnvironmentUpdateMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Replace => write!(f, "replace"),
            Self::Patch => write!(f, "patch"),
        }
    }
}

impl Default for EnvironmentUpdateMode {
    fn default() -> EnvironmentUpdateMode {
        Self::Replace
    }
}
