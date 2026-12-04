// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpReadiness {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "port")]
    pub port: u32,
    #[serde(rename = "path")]
    pub path: String,
}

impl HttpReadiness {
    pub fn new(kind: Kind, port: u32, path: String) -> HttpReadiness {
        HttpReadiness { kind, port, path }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "http")]
    Http,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Http
    }
}
