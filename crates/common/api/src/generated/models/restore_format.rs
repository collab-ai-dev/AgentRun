// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreFormat {
    #[serde(rename = "family")]
    pub family: String,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "virt", skip_serializing_if = "Option::is_none")]
    pub virt: Option<models::Virtualization>,
}

impl RestoreFormat {
    pub fn new(family: String, revision: u64) -> RestoreFormat {
        RestoreFormat {
            family,
            revision,
            virt: None,
        }
    }
}
