// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeLiveFs {
    #[serde(rename = "delivery")]
    pub delivery: models::NodeLiveFsDelivery,
    #[serde(rename = "capture")]
    pub capture: models::NodeLiveFsCapture,
    /// Only with capture remount_on_resume. How long a pause may take to stop the workload and write back what it stored in the live mounts, through a shared mapping of a file among it, before the capture. Absent is the node's budget; a node refuses a create that names more than it gives. A pause whose write-back does not end in time fails, and the sandbox runs on.
    #[serde(rename = "hold_budget_ms", skip_serializing_if = "Option::is_none")]
    pub hold_budget_ms: Option<u32>,
}

impl NodeLiveFs {
    pub fn new(
        delivery: models::NodeLiveFsDelivery,
        capture: models::NodeLiveFsCapture,
    ) -> NodeLiveFs {
        NodeLiveFs {
            delivery,
            capture,
            hold_budget_ms: None,
        }
    }
}
