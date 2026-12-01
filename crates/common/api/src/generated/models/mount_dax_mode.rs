// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MountDaxMode {
    #[serde(rename = "disabled")]
    Disabled,
    #[serde(rename = "window")]
    Window,
}

impl std::fmt::Display for MountDaxMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Disabled => write!(f, "disabled"),
            Self::Window => write!(f, "window"),
        }
    }
}

impl Default for MountDaxMode {
    fn default() -> MountDaxMode {
        Self::Disabled
    }
}
