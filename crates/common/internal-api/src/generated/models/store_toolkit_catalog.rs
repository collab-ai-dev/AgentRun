// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreToolkitCatalog {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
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
        epoch: String,
        revision: u64,
        toolkits: Vec<models::StoreToolkit>,
        hosts: Vec<String>,
    ) -> StoreToolkitCatalog {
        StoreToolkitCatalog {
            epoch,
            revision,
            toolkits,
            hosts,
        }
    }
}
