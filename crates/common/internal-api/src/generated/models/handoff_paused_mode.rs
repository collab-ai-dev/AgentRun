// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffPausedMode {
    #[serde(rename = "kind")]
    pub kind: Kind,
}

impl HandoffPausedMode {
    pub fn new(kind: Kind) -> HandoffPausedMode {
        HandoffPausedMode { kind }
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
