// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// CreateSource : What the sandbox starts from. A source never falls back.
/// What the sandbox starts from. A source never falls back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CreateSource {
    BootSource(models::BootSource),
    RestoreSource(models::RestoreSource),
}

impl Default for CreateSource {
    fn default() -> Self {
        Self::BootSource(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore")]
    Restore,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Restore
    }
}
