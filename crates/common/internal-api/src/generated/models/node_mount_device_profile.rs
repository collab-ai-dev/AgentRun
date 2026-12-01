// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMountDeviceProfile {
    #[serde(rename = "dax")]
    pub dax: models::NodeMountDax,
    #[serde(rename = "cache")]
    pub cache: models::NodeMountCachePreset,
    #[serde(rename = "request_queues")]
    pub request_queues: u64,
    #[serde(rename = "queue_size")]
    pub queue_size: u64,
}

impl NodeMountDeviceProfile {
    pub fn new(
        dax: models::NodeMountDax,
        cache: models::NodeMountCachePreset,
        request_queues: u64,
        queue_size: u64,
    ) -> NodeMountDeviceProfile {
        NodeMountDeviceProfile {
            dax,
            cache,
            request_queues,
            queue_size,
        }
    }
}
