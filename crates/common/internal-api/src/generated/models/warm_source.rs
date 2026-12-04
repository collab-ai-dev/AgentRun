// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WarmSource {
    BootStart(models::BootStart),
    WarmRestoreStart(models::WarmRestoreStart),
}

impl Default for WarmSource {
    fn default() -> Self {
        Self::BootStart(Default::default())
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
