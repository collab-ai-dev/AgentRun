// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Backend {
    #[serde(rename = "firecracker")]
    Firecracker,
    #[serde(rename = "cloud-hv")]
    CloudHv,
    #[serde(rename = "simulated")]
    Simulated,
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Firecracker => write!(f, "firecracker"),
            Self::CloudHv => write!(f, "cloud-hv"),
            Self::Simulated => write!(f, "simulated"),
        }
    }
}

impl Default for Backend {
    fn default() -> Backend {
        Self::Firecracker
    }
}
