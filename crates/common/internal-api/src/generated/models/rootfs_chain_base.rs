// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootfsChainBase {
    #[serde(rename = "layers")]
    pub layers: u32,
    #[serde(rename = "image")]
    pub image: String,
    #[serde(rename = "image_size")]
    pub image_size: u64,
}

impl RootfsChainBase {
    pub fn new(layers: u32, image: String, image_size: u64) -> RootfsChainBase {
        RootfsChainBase {
            layers,
            image,
            image_size,
        }
    }
}
