// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReadinessProbe {
    ExecReadiness(models::ExecReadiness),
    TcpReadiness(models::TcpReadiness),
    HttpReadiness(models::HttpReadiness),
}

impl Default for ReadinessProbe {
    fn default() -> Self {
        Self::ExecReadiness(Default::default())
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
