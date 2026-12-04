// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SnapshotRestore : A restore of a snapshot the caller may read.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRestore {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "snapshot")]
    pub snapshot: String,
}

impl SnapshotRestore {
    /// A restore of a snapshot the caller may read.
    pub fn new(kind: Kind, snapshot: String) -> SnapshotRestore {
        SnapshotRestore { kind, snapshot }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "snapshot")]
    Snapshot,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Snapshot
    }
}
