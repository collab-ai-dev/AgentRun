// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SandboxAnchor {
    ActiveAnchor(models::ActiveAnchor),
    ArchivedAnchor(models::ArchivedAnchor),
    DeletedAnchor(models::DeletedAnchor),
}

impl Default for SandboxAnchor {
    fn default() -> Self {
        Self::ActiveAnchor(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum State {
    #[serde(rename = "deleted")]
    Deleted,
}

impl Default for State {
    fn default() -> State {
        Self::Deleted
    }
}
