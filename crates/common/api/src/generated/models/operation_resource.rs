// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// OperationResource : The resource an operation acts on.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationResource {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "id")]
    pub id: String,
}

impl OperationResource {
    /// The resource an operation acts on.
    pub fn new(kind: Kind, id: String) -> OperationResource {
        OperationResource { kind, id }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "sandbox")]
    Sandbox,
    #[serde(rename = "template")]
    Template,
    #[serde(rename = "toolkit")]
    Toolkit,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Sandbox
    }
}
