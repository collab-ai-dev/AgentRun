// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateScratchDisk {
    /// Rounded up to whole GiB, as a create's is.
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "fs")]
    pub fs: models::MountEphemeralFs,
}

impl TemplateScratchDisk {
    pub fn new(size_bytes: u64, fs: models::MountEphemeralFs) -> TemplateScratchDisk {
        TemplateScratchDisk { size_bytes, fs }
    }
}
