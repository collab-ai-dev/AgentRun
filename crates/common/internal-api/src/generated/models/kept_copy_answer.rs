// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptCopyAnswer {
    /// The sandbox's anchor names the checkpoint, so a restore may still read it.
    #[serde(rename = "needed")]
    pub needed: bool,
}

impl KeptCopyAnswer {
    pub fn new(needed: bool) -> KeptCopyAnswer {
        KeptCopyAnswer { needed }
    }
}
