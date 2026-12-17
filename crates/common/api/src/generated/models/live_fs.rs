// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveFs {
    #[serde(rename = "delivery")]
    pub delivery: models::LiveFsDelivery,
    #[serde(rename = "capture")]
    pub capture: models::LiveFsCapture,
    /// How long the guest's hold before each pause may take: the sync that writes back what the workload stored, through a shared mapping of a live mount's file among it, before the capture. Absent is the node's reclaim step budget. A pause does not wait for the hold past it.
    #[serde(rename = "hold_budget_ms", skip_serializing_if = "Option::is_none")]
    pub hold_budget_ms: Option<u32>,
}

impl LiveFs {
    pub fn new(delivery: models::LiveFsDelivery, capture: models::LiveFsCapture) -> LiveFs {
        LiveFs {
            delivery,
            capture,
            hold_budget_ms: None,
        }
    }
}
