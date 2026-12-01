// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMountSourceKind {
    #[serde(rename = "host_directory")]
    HostDirectory,
    #[serde(rename = "external_socket")]
    ExternalSocket,
    #[serde(rename = "ephemeral")]
    Ephemeral,
    #[serde(rename = "in_band")]
    InBand,
    #[serde(rename = "provider")]
    Provider,
}

impl std::fmt::Display for NodeMountSourceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::HostDirectory => write!(f, "host_directory"),
            Self::ExternalSocket => write!(f, "external_socket"),
            Self::Ephemeral => write!(f, "ephemeral"),
            Self::InBand => write!(f, "in_band"),
            Self::Provider => write!(f, "provider"),
        }
    }
}

impl Default for NodeMountSourceKind {
    fn default() -> NodeMountSourceKind {
        Self::HostDirectory
    }
}
