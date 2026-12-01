// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMountCachePreset {
    #[serde(rename = "immutable_long_ttl")]
    ImmutableLongTtl,
    #[serde(rename = "exclusive_writeback")]
    ExclusiveWriteback,
    #[serde(rename = "shared_conservative")]
    SharedConservative,
}

impl std::fmt::Display for NodeMountCachePreset {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::ImmutableLongTtl => write!(f, "immutable_long_ttl"),
            Self::ExclusiveWriteback => write!(f, "exclusive_writeback"),
            Self::SharedConservative => write!(f, "shared_conservative"),
        }
    }
}

impl Default for NodeMountCachePreset {
    fn default() -> NodeMountCachePreset {
        Self::ImmutableLongTtl
    }
}
