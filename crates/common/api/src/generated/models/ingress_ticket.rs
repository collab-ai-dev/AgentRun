// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct IngressTicket {
    #[serde(rename = "ticket")]
    pub ticket: String,
    #[serde(rename = "expires_at_ms")]
    pub expires_at_ms: u64,
    #[serde(rename = "url")]
    pub url: String,
}

impl IngressTicket {
    pub fn new(ticket: String, expires_at_ms: u64, url: String) -> IngressTicket {
        IngressTicket {
            ticket,
            expires_at_ms,
            url,
        }
    }
}
