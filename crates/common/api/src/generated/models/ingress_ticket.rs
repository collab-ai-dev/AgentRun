// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IngressTicket {
    #[serde(rename = "ticket")]
    pub ticket: String,
    #[serde(rename = "expires_at_ms")]
    pub expires_at_ms: u64,
    #[serde(rename = "url")]
    pub url: String,
}

impl std::fmt::Debug for IngressTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngressTicket")
            .field("ticket", &"(secret)")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("url", &self.url)
            .finish()
    }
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
