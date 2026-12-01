// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountDax {
    #[serde(rename = "mode")]
    pub mode: models::MountDaxMode,
    #[serde(rename = "size_mib", skip_serializing_if = "Option::is_none")]
    pub size_mib: Option<u64>,
    #[serde(rename = "read_only", skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}

impl MountDax {
    pub fn new(mode: models::MountDaxMode) -> MountDax {
        MountDax {
            mode,
            size_mib: None,
            read_only: None,
        }
    }
}
