// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedImage {
    #[serde(rename = "role")]
    pub role: models::PublishedImageRole,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "filesystem")]
    pub filesystem: models::TemplateFilesystem,
    #[serde(
        rename = "object_compression",
        deserialize_with = "Option::deserialize"
    )]
    pub object_compression: Option<models::ObjectCompression>,
}

impl PublishedImage {
    pub fn new(
        role: models::PublishedImageRole,
        manifest_digest: String,
        filesystem: models::TemplateFilesystem,
        object_compression: Option<models::ObjectCompression>,
    ) -> PublishedImage {
        PublishedImage {
            role,
            manifest_digest,
            filesystem,
            object_compression,
        }
    }
}
