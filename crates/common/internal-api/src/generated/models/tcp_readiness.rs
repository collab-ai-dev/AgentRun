// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TcpReadiness {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "port")]
    pub port: u32,
}

impl TcpReadiness {
    pub fn new(kind: Kind, port: u32) -> TcpReadiness {
        TcpReadiness { kind, port }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "tcp")]
    Tcp,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Tcp
    }
}
