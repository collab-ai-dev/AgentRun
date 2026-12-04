// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarmProfileList {
    #[serde(rename = "profiles")]
    pub profiles: Vec<models::WarmProfile>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl WarmProfileList {
    pub fn new(profiles: Vec<models::WarmProfile>, next_cursor: Option<String>) -> WarmProfileList {
        WarmProfileList {
            profiles,
            next_cursor,
        }
    }
}
