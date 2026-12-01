// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// WarmTemplateView : What one tenant's read of one template its warm profile names resolves to, computed by the store so a take reads no store.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmTemplateView {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "template")]
    pub template: String,
    #[serde(rename = "kind")]
    pub kind: models::WarmTemplateKind,
    /// The record as that tenant's read of the template answers it; null where the read answers none.
    #[serde(rename = "record", deserialize_with = "Option::deserialize")]
    pub record: Option<models::StoreTemplateRecord>,
}

impl WarmTemplateView {
    /// What one tenant's read of one template its warm profile names resolves to, computed by the store so a take reads no store.
    pub fn new(
        tenant_id: String,
        template: String,
        kind: models::WarmTemplateKind,
        record: Option<models::StoreTemplateRecord>,
    ) -> WarmTemplateView {
        WarmTemplateView {
            tenant_id,
            template,
            kind,
            record,
        }
    }
}
