// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NodeStart {
    NodeBootConfigured(models::NodeBootConfigured),
    NodeBootRegistered(models::NodeBootRegistered),
    NodeRestoreStartupLocal(models::NodeRestoreStartupLocal),
    NodeRestoreStartupRegistered(models::NodeRestoreStartupRegistered),
    NodeRestoreSnapshotConfigured(models::NodeRestoreSnapshotConfigured),
    NodeRestoreSnapshotRegistered(models::NodeRestoreSnapshotRegistered),
}

impl Default for NodeStart {
    fn default() -> Self {
        Self::NodeBootConfigured(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore_snapshot_registered")]
    RestoreSnapshotRegistered,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::RestoreSnapshotRegistered
    }
}
