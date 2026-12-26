// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TemplateRuntimeBoot {
    TemplateKernelBoot(models::TemplateKernelBoot),
    TemplateFirmwareBoot(models::TemplateFirmwareBoot),
}

impl Default for TemplateRuntimeBoot {
    fn default() -> Self {
        Self::TemplateKernelBoot(Default::default())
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
