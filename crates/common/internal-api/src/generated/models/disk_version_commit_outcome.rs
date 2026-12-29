// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionCommitOutcome : `deleted` and `expired`: the version has ended, and its node drops its copy. `late`: `commit_not_after` is past by the store's clock, and the node sends the commit again. `superseded`: a newer run of the node was admitted. `stale_copies`: a condemnation took a named copy, and nothing was written.
/// `deleted` and `expired`: the version has ended, and its node drops its copy. `late`: `commit_not_after` is past by the store's clock, and the node sends the commit again. `superseded`: a newer run of the node was admitted. `stale_copies`: a condemnation took a named copy, and nothing was written.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskVersionCommitOutcome {
    #[serde(rename = "committed")]
    Committed,
    #[serde(rename = "fits")]
    Fits,
    #[serde(rename = "over_quota")]
    OverQuota,
    #[serde(rename = "deleted")]
    Deleted,
    #[serde(rename = "expired")]
    Expired,
    #[serde(rename = "late")]
    Late,
    #[serde(rename = "superseded")]
    Superseded,
    #[serde(rename = "stale_copies")]
    StaleCopies,
}

impl std::fmt::Display for DiskVersionCommitOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Committed => write!(f, "committed"),
            Self::Fits => write!(f, "fits"),
            Self::OverQuota => write!(f, "over_quota"),
            Self::Deleted => write!(f, "deleted"),
            Self::Expired => write!(f, "expired"),
            Self::Late => write!(f, "late"),
            Self::Superseded => write!(f, "superseded"),
            Self::StaleCopies => write!(f, "stale_copies"),
        }
    }
}

impl Default for DiskVersionCommitOutcome {
    fn default() -> DiskVersionCommitOutcome {
        Self::Committed
    }
}
