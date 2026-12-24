// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreToolkitCatalog {
    /// Grows with every write of a toolkit or of the hosts. The read's entity tag, and what the answer of such a write names in the header `agentrun-toolkit-revision`: a list of at least that revision carries the write.
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "toolkits")]
    pub toolkits: Vec<models::StoreToolkit>,
    #[serde(rename = "hosts")]
    pub hosts: Vec<String>,
}

impl StoreToolkitCatalog {
    pub fn new(
        revision: u64,
        toolkits: Vec<models::StoreToolkit>,
        hosts: Vec<String>,
    ) -> StoreToolkitCatalog {
        StoreToolkitCatalog {
            revision,
            toolkits,
            hosts,
        }
    }
}
