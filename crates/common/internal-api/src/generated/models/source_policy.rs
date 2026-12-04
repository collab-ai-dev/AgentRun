// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourcePolicy {
    LocalOnlySourcePolicy(models::LocalOnlySourcePolicy),
    RemoteSourcePolicy(models::RemoteSourcePolicy),
}

impl Default for SourcePolicy {
    fn default() -> Self {
        Self::LocalOnlySourcePolicy(Default::default())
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
