// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateDiskSectors {
    #[serde(rename = "logical_sector_bytes")]
    pub logical_sector_bytes: u32,
    #[serde(rename = "physical_sector_bytes")]
    pub physical_sector_bytes: u32,
}

impl TemplateDiskSectors {
    pub fn new(logical_sector_bytes: u32, physical_sector_bytes: u32) -> TemplateDiskSectors {
        TemplateDiskSectors {
            logical_sector_bytes,
            physical_sector_bytes,
        }
    }
}
