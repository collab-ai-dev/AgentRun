// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMountEphemeralFs {
    #[serde(rename = "ext4")]
    Ext4,
    #[serde(rename = "xfs")]
    Xfs,
}

impl std::fmt::Display for NodeMountEphemeralFs {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ext4 => write!(f, "ext4"),
            Self::Xfs => write!(f, "xfs"),
        }
    }
}

impl Default for NodeMountEphemeralFs {
    fn default() -> NodeMountEphemeralFs {
        Self::Ext4
    }
}
