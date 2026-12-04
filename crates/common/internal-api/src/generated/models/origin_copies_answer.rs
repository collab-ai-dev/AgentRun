// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginCopiesAnswer {
    #[serde(rename = "copies")]
    pub copies: Vec<models::OriginCopiesAnswerCopiesItem>,
}

impl OriginCopiesAnswer {
    pub fn new(copies: Vec<models::OriginCopiesAnswerCopiesItem>) -> OriginCopiesAnswer {
        OriginCopiesAnswer { copies }
    }
}
