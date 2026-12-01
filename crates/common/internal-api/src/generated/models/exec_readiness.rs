// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecReadiness {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "argv")]
    pub argv: Vec<String>,
}

impl ExecReadiness {
    pub fn new(kind: Kind, argv: Vec<String>) -> ExecReadiness {
        ExecReadiness { kind, argv }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "exec")]
    Exec,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Exec
    }
}
