// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MountEphemeralFs {
    #[serde(rename = "ext4")]
    Ext4,
    #[serde(rename = "xfs")]
    Xfs,
}

impl std::fmt::Display for MountEphemeralFs {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ext4 => write!(f, "ext4"),
            Self::Xfs => write!(f, "xfs"),
        }
    }
}

impl Default for MountEphemeralFs {
    fn default() -> MountEphemeralFs {
        Self::Ext4
    }
}
