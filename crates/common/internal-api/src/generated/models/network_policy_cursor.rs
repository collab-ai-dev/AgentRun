// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyCursor : Where a sync of one tenant scope stands. It grants no authority.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyCursor {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "epoch")]
    pub epoch: agentrun_identity::Uuid,
    #[serde(rename = "mode")]
    pub mode: models::NetworkPolicySyncMode,
    #[serde(rename = "after")]
    pub after: u64,
    #[serde(rename = "watermark")]
    pub watermark: u64,
}

impl NetworkPolicyCursor {
    /// Where a sync of one tenant scope stands. It grants no authority.
    pub fn new(
        tenant_id: String,
        epoch: agentrun_identity::Uuid,
        mode: models::NetworkPolicySyncMode,
        after: u64,
        watermark: u64,
    ) -> NetworkPolicyCursor {
        NetworkPolicyCursor {
            tenant_id,
            epoch,
            mode,
            after,
            watermark,
        }
    }
}
