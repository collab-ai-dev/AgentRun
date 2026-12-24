// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCatalogChanges {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
    /// The generation asked after is of another history of the database than `epoch`. The answer holds no entry, and the catalog is read again.
    #[serde(rename = "reset")]
    pub reset: bool,
    #[serde(rename = "generation")]
    pub generation: u64,
    #[serde(rename = "entries")]
    pub entries: Vec<models::TemplateCatalogEntry>,
    #[serde(rename = "complete")]
    pub complete: bool,
}

impl TemplateCatalogChanges {
    pub fn new(
        epoch: String,
        reset: bool,
        generation: u64,
        entries: Vec<models::TemplateCatalogEntry>,
        complete: bool,
    ) -> TemplateCatalogChanges {
        TemplateCatalogChanges {
            epoch,
            reset,
            generation,
            entries,
            complete,
        }
    }
}
