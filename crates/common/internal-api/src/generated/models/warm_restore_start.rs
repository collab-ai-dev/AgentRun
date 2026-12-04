// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmRestoreStart {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "template")]
    pub template: String,
}

impl WarmRestoreStart {
    pub fn new(kind: Kind, template: String) -> WarmRestoreStart {
        WarmRestoreStart { kind, template }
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
