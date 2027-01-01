// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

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
    pub virt: Option<models::Virt>,
    /// The name of the network link the node gives its guests, or that a saved guest holds in its memory. A saved guest that holds one is restored only on a node of the same one.
    #[serde(rename = "guest_link", skip_serializing_if = "Option::is_none")]
    pub guest_link: Option<String>,
}

impl RestoreFormat {
    pub fn new(family: String, revision: u64) -> RestoreFormat {
        RestoreFormat {
            family,
            revision,
            virt: None,
            guest_link: None,
        }
    }
}
