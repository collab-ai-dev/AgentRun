// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionRecordOutcome : `not_found`: no record, and nothing says that the version ended, so it may still be on its way. `ended`: it was deleted, or its end time has come. `earlier`: the end time asked for lies before the one that stands, and `only_later` was set.
/// `not_found`: no record, and nothing says that the version ended, so it may still be on its way. `ended`: it was deleted, or its end time has come. `earlier`: the end time asked for lies before the one that stands, and `only_later` was set.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskVersionRecordOutcome {
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "ended")]
    Ended,
    #[serde(rename = "earlier")]
    Earlier,
}

impl std::fmt::Display for DiskVersionRecordOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Done => write!(f, "done"),
            Self::NotFound => write!(f, "not_found"),
            Self::Ended => write!(f, "ended"),
            Self::Earlier => write!(f, "earlier"),
        }
    }
}

impl Default for DiskVersionRecordOutcome {
    fn default() -> DiskVersionRecordOutcome {
        Self::Done
    }
}
