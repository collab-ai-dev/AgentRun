// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionDurability : `local` and `uploading` versions are lost with their node; a `durable` one is not.
/// `local` and `uploading` versions are lost with their node; a `durable` one is not.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskVersionDurability {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "uploading")]
    Uploading,
    #[serde(rename = "durable")]
    Durable,
}

impl std::fmt::Display for DiskVersionDurability {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Local => write!(f, "local"),
            Self::Uploading => write!(f, "uploading"),
            Self::Durable => write!(f, "durable"),
        }
    }
}

impl Default for DiskVersionDurability {
    fn default() -> DiskVersionDurability {
        Self::Local
    }
}
