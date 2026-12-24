// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// ConnectTicket : A renewed connect ticket. It names no endpoint.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectTicket {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "ticket")]
    pub ticket: String,
    #[serde(rename = "expires_at_ms")]
    pub expires_at_ms: u64,
}

impl std::fmt::Debug for ConnectTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectTicket")
            .field("sandbox_id", &self.sandbox_id)
            .field("ticket", &"(secret)")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl ConnectTicket {
    /// A renewed connect ticket. It names no endpoint.
    pub fn new(sandbox_id: String, ticket: String, expires_at_ms: u64) -> ConnectTicket {
        ConnectTicket {
            sandbox_id,
            ticket,
            expires_at_ms,
        }
    }
}
