// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeBackend {
    #[serde(rename = "firecracker")]
    Firecracker,
    #[serde(rename = "cloud-hv")]
    CloudHv,
    #[serde(rename = "simulated")]
    Simulated,
}

impl std::fmt::Display for NodeBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Firecracker => write!(f, "firecracker"),
            Self::CloudHv => write!(f, "cloud-hv"),
            Self::Simulated => write!(f, "simulated"),
        }
    }
}

impl Default for NodeBackend {
    fn default() -> NodeBackend {
        Self::Firecracker
    }
}
