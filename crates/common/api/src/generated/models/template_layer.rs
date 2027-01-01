// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// TemplateLayer : A read-only layer of a template version's root.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateLayer {
    #[serde(rename = "digest")]
    pub digest: String,
    /// The bytes that the origin stores of the layer.
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
}

impl TemplateLayer {
    /// A read-only layer of a template version's root.
    pub fn new(digest: String, size_bytes: u64) -> TemplateLayer {
        TemplateLayer { digest, size_bytes }
    }
}
