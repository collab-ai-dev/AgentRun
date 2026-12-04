// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// AnchorWrite : What one anchor command did. `replaced` is the anchor the command replaced, null where there was none and where the command was an exact replay of one already applied, whose predecessor the store no longer holds. A writer reads what it released from it: a delete of an anchor with a resume still pending releases the pending archive's kept copy on the node it was taken on.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorWrite {
    #[serde(rename = "anchor")]
    pub anchor: models::SandboxAnchor,
    #[serde(rename = "replaced", deserialize_with = "Option::deserialize")]
    pub replaced: Option<models::SandboxAnchor>,
}

impl AnchorWrite {
    /// What one anchor command did. `replaced` is the anchor the command replaced, null where there was none and where the command was an exact replay of one already applied, whose predecessor the store no longer holds. A writer reads what it released from it: a delete of an anchor with a resume still pending releases the pending archive's kept copy on the node it was taken on.
    pub fn new(
        anchor: models::SandboxAnchor,
        replaced: Option<models::SandboxAnchor>,
    ) -> AnchorWrite {
        AnchorWrite { anchor, replaced }
    }
}
