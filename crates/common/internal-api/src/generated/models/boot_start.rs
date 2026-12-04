// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootStart {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "template")]
    pub template: String,
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "vcpus_resize", skip_serializing_if = "Option::is_none")]
    pub vcpus_resize: Option<models::VcpusResize>,
    #[serde(rename = "mem_resize", skip_serializing_if = "Option::is_none")]
    pub mem_resize: Option<models::MemResize>,
}

impl BootStart {
    pub fn new(kind: Kind, template: String) -> BootStart {
        BootStart {
            kind,
            template,
            vcpus: None,
            mem_mib: None,
            vcpus_resize: None,
            mem_resize: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "boot")]
    Boot,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Boot
    }
}
