// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataPlane {
    #[serde(rename = "mode")]
    pub mode: Mode,
    /// The owner node's data-plane address.
    #[serde(rename = "endpoint")]
    pub endpoint: String,
    #[serde(rename = "protocol")]
    pub protocol: Protocol,
}

impl DataPlane {
    pub fn new(mode: Mode, endpoint: String, protocol: Protocol) -> DataPlane {
        DataPlane {
            mode,
            endpoint,
            protocol,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Mode {
    #[serde(rename = "redirect")]
    Redirect,
}

impl Default for Mode {
    fn default() -> Mode {
        Self::Redirect
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Protocol {
    #[serde(rename = "sandbox-vsock-http-upgrade-v1")]
    SandboxVsockHttpUpgradeV1,
}

impl Default for Protocol {
    fn default() -> Protocol {
        Self::SandboxVsockHttpUpgradeV1
    }
}
