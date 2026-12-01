// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactBlob {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size")]
    pub size: u64,
    #[serde(rename = "media_type")]
    pub media_type: String,
}

impl ArtifactBlob {
    pub fn new(name: String, digest: String, size: u64, media_type: String) -> ArtifactBlob {
        ArtifactBlob {
            name,
            digest,
            size,
            media_type,
        }
    }
}
