// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRunningMode {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "stop_timeout_secs")]
    pub stop_timeout_secs: u32,
    #[serde(rename = "rounds", skip_serializing_if = "Option::is_none")]
    pub rounds: Option<models::HandoffRounds>,
}

impl HandoffRunningMode {
    pub fn new(kind: Kind, stop_timeout_secs: u32) -> HandoffRunningMode {
        HandoffRunningMode {
            kind,
            stop_timeout_secs,
            rounds: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "running")]
    Running,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Running
    }
}
