// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateFirmwareBoot {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "firmware")]
    pub firmware: models::TemplateFirmware,
    #[serde(rename = "firmware_state")]
    pub firmware_state: FirmwareState,
    #[serde(rename = "disk")]
    pub disk: models::TemplateDiskSectors,
    #[serde(rename = "vm_shape", skip_serializing_if = "Option::is_none")]
    pub vm_shape: Option<models::TemplateVmShape>,
}

impl TemplateFirmwareBoot {
    pub fn new(
        kind: Kind,
        firmware: models::TemplateFirmware,
        firmware_state: FirmwareState,
        disk: models::TemplateDiskSectors,
    ) -> TemplateFirmwareBoot {
        TemplateFirmwareBoot {
            kind,
            firmware,
            firmware_state,
            disk,
            vm_shape: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "uefi")]
    Uefi,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Uefi
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum FirmwareState {
    #[serde(rename = "volatile")]
    Volatile,
}

impl Default for FirmwareState {
    fn default() -> FirmwareState {
        Self::Volatile
    }
}
