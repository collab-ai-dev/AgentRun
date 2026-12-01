// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RestoreFrom {
    StartupRestore(models::StartupRestore),
    SnapshotRestore(models::SnapshotRestore),
}

impl Default for RestoreFrom {
    fn default() -> Self {
        Self::StartupRestore(Default::default())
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
