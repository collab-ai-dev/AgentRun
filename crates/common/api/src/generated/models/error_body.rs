// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// ErrorBody : The body of every public error.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    #[serde(rename = "code")]
    pub code: models::ErrorCode,
    /// Human text; never a dependency's raw message.
    #[serde(rename = "message")]
    pub message: String,
    /// Whether the same request may succeed later.
    #[serde(rename = "retryable")]
    pub retryable: bool,
    /// The request's ID, as `X-AgentRun-Request-Id` carries it.
    #[serde(rename = "request_id")]
    pub request_id: String,
    /// Only on a failed create: every attempt it dispatched. A delete of each is safe.
    #[serde(rename = "sandbox_ids", skip_serializing_if = "Option::is_none")]
    pub sandbox_ids: Option<Vec<String>>,
    /// Present where `Retry-After` is sent.
    #[serde(rename = "retry_after_ms", skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    /// Only on `owner_unavailable` where the cell looked past the silent owner: when the last replica of the protected sandbox was committed. A sandbox whose host is lost restores from it.
    #[serde(rename = "replicated_at_ms", skip_serializing_if = "Option::is_none")]
    pub replicated_at_ms: Option<u64>,
    /// Only on `owner_unavailable` of a guest port whose sandbox runs: what the guest's agent said of the port. `guest_port_refused`: nothing listens there, as while a server starts. `guest_port_timeout`, `guest_port_unreachable`, `guest_port_unavailable`: the port did not take the connection. `forward_exhausted`: the guest forwards as many connections as it may. A client reads a reason it does not know as none.
    #[serde(rename = "reason", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ErrorBody {
    /// The body of every public error.
    pub fn new(
        code: models::ErrorCode,
        message: String,
        retryable: bool,
        request_id: String,
    ) -> ErrorBody {
        ErrorBody {
            code,
            message,
            retryable,
            request_id,
            sandbox_ids: None,
            retry_after_ms: None,
            replicated_at_ms: None,
            reason: None,
        }
    }
}
