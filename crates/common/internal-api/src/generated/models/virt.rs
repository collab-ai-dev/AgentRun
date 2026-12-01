// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Virt {
    #[serde(rename = "hardware")]
    Hardware,
    #[serde(rename = "pvm")]
    Pvm,
}

impl std::fmt::Display for Virt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Hardware => write!(f, "hardware"),
            Self::Pvm => write!(f, "pvm"),
        }
    }
}

impl Default for Virt {
    fn default() -> Virt {
        Self::Hardware
    }
}
