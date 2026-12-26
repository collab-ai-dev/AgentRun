// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PortTicket {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "port")]
    pub port: u32,
    #[serde(rename = "ticket")]
    pub ticket: String,
    #[serde(rename = "expires_at_ms")]
    pub expires_at_ms: u64,
}

impl std::fmt::Debug for PortTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortTicket")
            .field("sandbox_id", &self.sandbox_id)
            .field("port", &self.port)
            .field("ticket", &"(secret)")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl PortTicket {
    pub fn new(sandbox_id: String, port: u32, ticket: String, expires_at_ms: u64) -> PortTicket {
        PortTicket {
            sandbox_id,
            port,
            ticket,
            expires_at_ms,
        }
    }
}
