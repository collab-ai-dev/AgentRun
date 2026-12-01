// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// StartupRestore : A restore of the template's startup checkpoint.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupRestore {
    #[serde(rename = "kind")]
    pub kind: Kind,
}

impl StartupRestore {
    /// A restore of the template's startup checkpoint.
    pub fn new(kind: Kind) -> StartupRestore {
        StartupRestore { kind }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "startup")]
    Startup,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Startup
    }
}
