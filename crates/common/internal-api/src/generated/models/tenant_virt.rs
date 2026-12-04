// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TenantVirt {
    #[serde(rename = "any")]
    Any,
    #[serde(rename = "hardware")]
    Hardware,
    #[serde(rename = "pvm")]
    Pvm,
}

impl std::fmt::Display for TenantVirt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Any => write!(f, "any"),
            Self::Hardware => write!(f, "hardware"),
            Self::Pvm => write!(f, "pvm"),
        }
    }
}

impl Default for TenantVirt {
    fn default() -> TenantVirt {
        Self::Any
    }
}
