// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplatePlatform {
    #[serde(rename = "os")]
    pub os: Os,
    #[serde(rename = "architecture")]
    pub architecture: Architecture,
}

impl TemplatePlatform {
    pub fn new(os: Os, architecture: Architecture) -> TemplatePlatform {
        TemplatePlatform { os, architecture }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Os {
    #[serde(rename = "linux")]
    Linux,
    #[serde(rename = "android")]
    Android,
    #[serde(rename = "windows")]
    Windows,
    #[serde(rename = "macos")]
    Macos,
}

impl Default for Os {
    fn default() -> Os {
        Self::Linux
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Architecture {
    #[serde(rename = "x86_64")]
    X8664,
    #[serde(rename = "aarch64")]
    Aarch64,
}

impl Default for Architecture {
    fn default() -> Architecture {
        Self::X8664
    }
}
