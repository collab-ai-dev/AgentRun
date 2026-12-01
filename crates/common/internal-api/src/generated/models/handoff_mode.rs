// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HandoffMode {
    HandoffRunningMode(models::HandoffRunningMode),
    HandoffPausedMode(models::HandoffPausedMode),
}

impl Default for HandoffMode {
    fn default() -> Self {
        Self::HandoffRunningMode(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "paused")]
    Paused,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Paused
    }
}
