// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmCreated {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
}

impl WarmCreated {
    pub fn new(sandbox_id: String) -> WarmCreated {
        WarmCreated { sandbox_id }
    }
}
