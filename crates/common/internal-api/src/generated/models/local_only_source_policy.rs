// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalOnlySourcePolicy {
    #[serde(rename = "kind")]
    pub kind: Kind,
}

impl LocalOnlySourcePolicy {
    pub fn new(kind: Kind) -> LocalOnlySourcePolicy {
        LocalOnlySourcePolicy { kind }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "local_only")]
    LocalOnly,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::LocalOnly
    }
}
