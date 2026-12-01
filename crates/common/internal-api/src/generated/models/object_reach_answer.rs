// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectReachAnswer {
    #[serde(rename = "reached")]
    pub reached: Vec<String>,
}

impl ObjectReachAnswer {
    pub fn new(reached: Vec<String>) -> ObjectReachAnswer {
        ObjectReachAnswer { reached }
    }
}
