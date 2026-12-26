// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseSandbox {
    /// False takes a filesystem-only pause.
    #[serde(rename = "memory", skip_serializing_if = "Option::is_none")]
    pub memory: Option<bool>,
    /// True is refused.
    #[serde(
        rename = "requireHealthyGuest",
        skip_serializing_if = "Option::is_none"
    )]
    pub require_healthy_guest: Option<bool>,
}

impl PauseSandbox {
    pub fn new() -> PauseSandbox {
        PauseSandbox {
            memory: None,
            require_healthy_guest: None,
        }
    }
}
