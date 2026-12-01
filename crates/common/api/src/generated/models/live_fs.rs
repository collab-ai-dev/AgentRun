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
}

impl LiveFs {
    pub fn new(delivery: models::LiveFsDelivery, capture: models::LiveFsCapture) -> LiveFs {
        LiveFs { delivery, capture }
    }
}
