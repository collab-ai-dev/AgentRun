// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SnapshotReuse : How often the caller intends to restore the snapshot this request produces. The node cannot know: it can watch a source be cloned and price it, but only after the restores it should have been ready for have started, which is where the cost of getting ready then lands. `many` lets it lay the snapshot's private contiguous copy out ahead of the first restore. A hint and never a promise -- the node still prices one clone and copies only if that clone was slow.
/// How often the caller intends to restore the snapshot this request produces. The node cannot know: it can watch a source be cloned and price it, but only after the restores it should have been ready for have started, which is where the cost of getting ready then lands. `many` lets it lay the snapshot's private contiguous copy out ahead of the first restore. A hint and never a promise -- the node still prices one clone and copies only if that clone was slow.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SnapshotReuse {
    #[serde(rename = "once")]
    Once,
    #[serde(rename = "many")]
    Many,
}

impl std::fmt::Display for SnapshotReuse {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Once => write!(f, "once"),
            Self::Many => write!(f, "many"),
        }
    }
}

impl Default for SnapshotReuse {
    fn default() -> SnapshotReuse {
        Self::Once
    }
}
