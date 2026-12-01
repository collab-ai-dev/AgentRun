// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataPlaneEndpoint {
    #[serde(rename = "mode")]
    pub mode: Mode,
    #[serde(rename = "endpoint")]
    pub endpoint: String,
    #[serde(rename = "protocol")]
    pub protocol: Protocol,
}

impl DataPlaneEndpoint {
    pub fn new(mode: Mode, endpoint: String, protocol: Protocol) -> DataPlaneEndpoint {
        DataPlaneEndpoint {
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
    #[serde(rename = "proxy")]
    Proxy,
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
