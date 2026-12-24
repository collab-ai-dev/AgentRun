// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// ObjectCopyRef : An object and the physical copy of it on the origin (`objects/<name>.<copy>`); `new` where the publication stored the copy rather than reusing a present one.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectCopyRef {
    #[serde(rename = "name")]
    pub name: String,
    /// One upload of an object: the suffix of its key on the origin.
    #[serde(rename = "copy")]
    pub copy: String,
    #[serde(rename = "new", skip_serializing_if = "Option::is_none")]
    pub new: Option<bool>,
}

impl ObjectCopyRef {
    /// An object and the physical copy of it on the origin (`objects/<name>.<copy>`); `new` where the publication stored the copy rather than reusing a present one.
    pub fn new(name: String, copy: String) -> ObjectCopyRef {
        ObjectCopyRef {
            name,
            copy,
            new: None,
        }
    }
}
