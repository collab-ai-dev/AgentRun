// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeLiveFsCapture {
    #[serde(rename = "no_capture")]
    NoCapture,
    #[serde(rename = "detach_on_pause")]
    DetachOnPause,
    #[serde(rename = "remount_on_resume")]
    RemountOnResume,
}

impl std::fmt::Display for NodeLiveFsCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NoCapture => write!(f, "no_capture"),
            Self::DetachOnPause => write!(f, "detach_on_pause"),
            Self::RemountOnResume => write!(f, "remount_on_resume"),
        }
    }
}

impl Default for NodeLiveFsCapture {
    fn default() -> NodeLiveFsCapture {
        Self::NoCapture
    }
}
