// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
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
