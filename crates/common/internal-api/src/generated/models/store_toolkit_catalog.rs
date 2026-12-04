// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreToolkitCatalog {
    #[serde(rename = "toolkits")]
    pub toolkits: Vec<models::StoreToolkit>,
    #[serde(rename = "hosts")]
    pub hosts: Vec<String>,
}

impl StoreToolkitCatalog {
    pub fn new(toolkits: Vec<models::StoreToolkit>, hosts: Vec<String>) -> StoreToolkitCatalog {
        StoreToolkitCatalog { toolkits, hosts }
    }
}
