// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountDeviceProfile {
    #[serde(rename = "dax")]
    pub dax: models::MountDax,
    #[serde(rename = "cache")]
    pub cache: models::MountCachePreset,
    #[serde(rename = "request_queues")]
    pub request_queues: u64,
    #[serde(rename = "queue_size")]
    pub queue_size: u64,
}

impl MountDeviceProfile {
    pub fn new(
        dax: models::MountDax,
        cache: models::MountCachePreset,
        request_queues: u64,
        queue_size: u64,
    ) -> MountDeviceProfile {
        MountDeviceProfile {
            dax,
            cache,
            request_queues,
            queue_size,
        }
    }
}
