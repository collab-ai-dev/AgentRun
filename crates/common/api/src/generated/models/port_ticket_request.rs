// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortTicketRequest {
    #[serde(rename = "ttl_secs", skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
}

impl PortTicketRequest {
    pub fn new() -> PortTicketRequest {
        PortTicketRequest { ttl_secs: None }
    }
}
