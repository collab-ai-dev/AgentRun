// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// GuestSupervisedCommand : An application the guest's agent keeps alive, by the name it runs under: whether it runs now, how often the agent started it again, how often a failed liveness ended it, and how it last ended.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestSupervisedCommand {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "running")]
    pub running: bool,
    #[serde(rename = "restarts")]
    pub restarts: u64,
    #[serde(rename = "liveness_kills")]
    pub liveness_kills: u64,
    #[serde(rename = "last_end", skip_serializing_if = "Option::is_none")]
    pub last_end: Option<models::GuestSupervisedEnd>,
}

impl GuestSupervisedCommand {
    /// An application the guest's agent keeps alive, by the name it runs under: whether it runs now, how often the agent started it again, how often a failed liveness ended it, and how it last ended.
    pub fn new(
        name: String,
        running: bool,
        restarts: u64,
        liveness_kills: u64,
    ) -> GuestSupervisedCommand {
        GuestSupervisedCommand {
            name,
            running,
            restarts,
            liveness_kills,
            last_end: None,
        }
    }
}
