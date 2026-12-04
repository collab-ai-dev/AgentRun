// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeNoticeKind {
    #[serde(rename = "release_kept_copy")]
    ReleaseKeptCopy,
    #[serde(rename = "cancel_fork_child")]
    CancelForkChild,
}

impl std::fmt::Display for NodeNoticeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::ReleaseKeptCopy => write!(f, "release_kept_copy"),
            Self::CancelForkChild => write!(f, "cancel_fork_child"),
        }
    }
}

impl Default for NodeNoticeKind {
    fn default() -> NodeNoticeKind {
        Self::ReleaseKeptCopy
    }
}
