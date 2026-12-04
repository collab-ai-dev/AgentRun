// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// ObjectCopy : An object the manifests name, and the key suffix of its copy on the origin.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectCopy {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "copy")]
    pub copy: String,
}

impl ObjectCopy {
    /// An object the manifests name, and the key suffix of its copy on the origin.
    pub fn new(name: String, copy: String) -> ObjectCopy {
        ObjectCopy { name, copy }
    }
}
