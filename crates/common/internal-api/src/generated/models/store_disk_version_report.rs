// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreDiskVersionReport {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "report")]
    pub report: models::DiskVersionReport,
}

impl StoreDiskVersionReport {
    pub fn new(
        caller: models::NodeInstanceKey,
        report: models::DiskVersionReport,
    ) -> StoreDiskVersionReport {
        StoreDiskVersionReport { caller, report }
    }
}
