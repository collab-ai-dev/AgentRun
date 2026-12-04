// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmResolution {
    #[serde(rename = "state")]
    pub state: models::WarmResolutionState,
    #[serde(rename = "key", deserialize_with = "Option::deserialize")]
    pub key: Option<String>,
    #[serde(rename = "message")]
    pub message: String,
}

impl WarmResolution {
    pub fn new(
        state: models::WarmResolutionState,
        key: Option<String>,
        message: String,
    ) -> WarmResolution {
        WarmResolution {
            state,
            key,
            message,
        }
    }
}
