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
}

impl NodeLiveFs {
    pub fn new(
        delivery: models::NodeLiveFsDelivery,
        capture: models::NodeLiveFsCapture,
    ) -> NodeLiveFs {
        NodeLiveFs { delivery, capture }
    }
}
