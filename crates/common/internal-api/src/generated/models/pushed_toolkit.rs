// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushedToolkit {
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    /// The physical copy the toolkit's build stored at the cell's durable origin (`objects/<digest>.<copy>`): a node that does not hold the image fetches it there. Absent, a node serves the image only from its own copy.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}

impl PushedToolkit {
    pub fn new(digest: String, size_bytes: u64) -> PushedToolkit {
        PushedToolkit {
            digest,
            size_bytes,
            copy: None,
        }
    }
}
