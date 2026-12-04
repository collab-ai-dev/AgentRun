// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum RemoteMemoryBackend {
    #[serde(rename = "device")]
    Device,
}

impl std::fmt::Display for RemoteMemoryBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Device => write!(f, "device"),
        }
    }
}

impl Default for RemoteMemoryBackend {
    fn default() -> RemoteMemoryBackend {
        Self::Device
    }
}
