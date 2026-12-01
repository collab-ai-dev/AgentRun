// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// BootSource : A boot of a template.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootSource {
    #[serde(rename = "kind")]
    pub kind: Kind,
    /// A template version (`owner/name@N`), a template name (`owner/name`: the latest version, or for a startup restore the highest version with a ready startup checkpoint), or a bare name.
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

impl BootSource {
    /// A boot of a template.
    pub fn new(kind: Kind, template: String) -> BootSource {
        BootSource {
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
