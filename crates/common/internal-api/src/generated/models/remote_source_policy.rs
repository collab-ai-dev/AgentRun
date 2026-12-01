// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteSourcePolicy {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "allowed")]
    pub allowed: Vec<models::SourceClass>,
}

impl RemoteSourcePolicy {
    pub fn new(kind: Kind, allowed: Vec<models::SourceClass>) -> RemoteSourcePolicy {
        RemoteSourcePolicy { kind, allowed }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "remote")]
    Remote,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Remote
    }
}
