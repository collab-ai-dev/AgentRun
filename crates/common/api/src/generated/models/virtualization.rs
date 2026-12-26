// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// Virtualization : The kind of node a memory was saved on; only that kind reads it.
/// The kind of node a memory was saved on; only that kind reads it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Virtualization {
    #[serde(rename = "hardware")]
    Hardware,
    #[serde(rename = "pvm")]
    Pvm,
}

impl std::fmt::Display for Virtualization {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Hardware => write!(f, "hardware"),
            Self::Pvm => write!(f, "pvm"),
        }
    }
}

impl Default for Virtualization {
    fn default() -> Virtualization {
        Self::Hardware
    }
}
