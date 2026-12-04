// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SourceClass {
    #[serde(rename = "local_complete")]
    LocalComplete,
    #[serde(rename = "local_sparse")]
    LocalSparse,
    #[serde(rename = "peer")]
    Peer,
    #[serde(rename = "oci_registry")]
    OciRegistry,
    #[serde(rename = "object_store")]
    ObjectStore,
}

impl std::fmt::Display for SourceClass {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::LocalComplete => write!(f, "local_complete"),
            Self::LocalSparse => write!(f, "local_sparse"),
            Self::Peer => write!(f, "peer"),
            Self::OciRegistry => write!(f, "oci_registry"),
            Self::ObjectStore => write!(f, "object_store"),
        }
    }
}

impl Default for SourceClass {
    fn default() -> SourceClass {
        Self::LocalComplete
    }
}
