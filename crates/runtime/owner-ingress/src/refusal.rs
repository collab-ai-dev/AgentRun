//! A request's refusal: a data-plane code with its body, or the owner's marked `421 not_here`.
//!
//! Only owner ingress's own `not_here` carries the marker (`x-agentrun-owner-not-here: 1`); it
//! is an answer to the public ingress, which passes to the next candidate, and never a client's.

use std::borrow::Cow;
use std::fmt;

use agentrun_error::{BodyCode, DataPlaneCode, ErrorBody};
use agentrun_guest_wire::ForwardRefusal;
use agentrun_identity::RequestId;
use agentrun_relay::{NOT_HERE_HEADER, PORT_CLOSED, REFUSED_HEADER};
use bytes::Bytes;
use http::header::{CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use http::{Method, Response, StatusCode};

use crate::body::{Body, full};

/// What a refusal answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    /// A data-plane code, with its status.
    Code(DataPlaneCode),
    /// The marked `421`: this node does not hold the sandbox.
    NotHere,
}

/// Why a session was refused, for the refusal counter's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusalReason {
    /// The route's lifecycle state takes no session.
    State,
    /// The control process holds the guest's data plane.
    Held,
    /// A connection bound.
    Limit,
    /// The ticket, the forwarded metadata or the request.
    Request,
    /// The node does not hold the sandbox, or has heard no full state.
    Route,
    /// The guest, its agent or a wake.
    Guest,
}

/// A refusal of one request.
#[derive(Clone, PartialEq, Eq)]
pub struct Refusal {
    answer: Answer,
    message: Cow<'static, str>,
    retry_after_secs: Option<u32>,
    reason: RefusalReason,
    safe_method: bool,
    /// What the guest's forwarder said of the port.
    forward: Option<ForwardRefusal>,
}

impl Refusal {
    /// A refusal with `code`; a code whose row fixes a `Retry-After` carries it.
    pub fn code(
        code: DataPlaneCode,
        reason: RefusalReason,
        message: impl Into<Cow<'static, str>>,
    ) -> Self {
        Refusal {
            answer: Answer::Code(code),
            message: message.into(),
            retry_after_secs: code.fixed_retry_after_secs(),
            reason,
            safe_method: false,
            forward: None,
        }
    }

    /// The marked `421 not_here`.
    pub fn not_here() -> Self {
        Refusal {
            answer: Answer::NotHere,
            message: Cow::Borrowed("this node does not hold the sandbox"),
            retry_after_secs: None,
            reason: RefusalReason::Route,
            safe_method: false,
            forward: None,
        }
    }

    /// `400 invalid_ingress_request`.
    pub fn invalid(message: impl Into<Cow<'static, str>>) -> Self {
        Refusal::code(
            DataPlaneCode::InvalidIngressRequest,
            RefusalReason::Request,
            message,
        )
    }

    /// `503 owner_unavailable`, `Retry-After: 1`.
    pub fn unavailable(reason: RefusalReason, message: impl Into<Cow<'static, str>>) -> Self {
        Refusal::code(DataPlaneCode::OwnerUnavailable, reason, message)
    }

    /// `503 owner_unavailable` of a guest that runs and whose agent refused the forward: the port
    /// got nothing, and the body says why.
    pub fn forward(refusal: ForwardRefusal) -> Self {
        let message = format!("the guest port refused the forward: {}", refusal.as_str());
        Refusal {
            forward: Some(refusal),
            ..Refusal::unavailable(RefusalReason::Guest, message)
        }
    }

    /// `504 outcome_unknown`: the request went to the guest, which may have acted on it, and no
    /// answer came. Only a request whose `method` has no effect by contract may be sent again.
    pub fn outcome_unknown(method: &Method, message: impl Into<Cow<'static, str>>) -> Self {
        let mut refusal =
            Refusal::code(DataPlaneCode::OutcomeUnknown, RefusalReason::Guest, message);
        refusal.safe_method = method.is_safe();
        refusal.retry_after_secs = refusal.retryable().then_some(1);
        refusal
    }

    /// Whether the client may send the same request again.
    pub fn retryable(&self) -> bool {
        self.data_plane_code()
            .is_some_and(|code| code.retryable_for(self.safe_method))
    }

    /// The same refusal with another `Retry-After`, at least one second; only a retryable code
    /// carries one.
    pub fn with_retry_after_secs(mut self, secs: u32) -> Self {
        if self.retryable() {
            self.retry_after_secs = Some(secs.max(1));
        }
        self
    }

    /// What the refusal answers.
    pub fn answer(&self) -> Answer {
        self.answer
    }

    /// The data-plane code, unless the refusal is `not_here`.
    pub fn data_plane_code(&self) -> Option<DataPlaneCode> {
        match self.answer {
            Answer::Code(code) => Some(code),
            Answer::NotHere => None,
        }
    }

    /// Why the session was refused.
    pub fn reason(&self) -> RefusalReason {
        self.reason
    }

    /// The human text.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The `Retry-After` seconds, if any.
    pub fn retry_after_secs(&self) -> Option<u32> {
        self.retry_after_secs
    }

    /// The HTTP status.
    pub fn status(&self) -> StatusCode {
        match self.answer {
            Answer::Code(code) => {
                StatusCode::from_u16(code.status().0).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
            }
            Answer::NotHere => StatusCode::MISDIRECTED_REQUEST,
        }
    }

    /// The response: the native error body, `Retry-After` where it has one, and the marker on
    /// `not_here`.
    pub fn into_response(self, request_id: RequestId) -> Response<Body> {
        let status = self.status();
        let retryable = self.retryable();
        let body = match self.answer {
            Answer::Code(code) => {
                let body = ErrorBody {
                    code: BodyCode::DataPlane(code),
                    message: self.message.into_owned(),
                    retryable,
                    request_id: request_id.to_string(),
                    sandbox_ids: None,
                    retry_after_ms: self.retry_after_secs.map(|secs| u64::from(secs) * 1_000),
                    replicated_at_ms: None,
                    reason: (self.forward).map(|refusal| refusal.as_str().to_owned()),
                };
                serde_json::to_vec(&body)
                    .map(Bytes::from)
                    .unwrap_or_default()
            }
            Answer::NotHere => Bytes::new(),
        };
        let mut response = Response::new(full(body));
        *response.status_mut() = status;
        let headers = response.headers_mut();
        if let Answer::Code(code) = self.answer {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            let mark = if self.forward == Some(ForwardRefusal::GuestPortRefused) {
                PORT_CLOSED
            } else {
                code.as_str()
            };
            headers.insert(REFUSED_HEADER, HeaderValue::from_static(mark));
        }
        if let Some(secs) = self.retry_after_secs {
            headers.insert(RETRY_AFTER, HeaderValue::from(secs));
        }
        if self.answer == Answer::NotHere {
            headers.insert(NOT_HERE_HEADER, HeaderValue::from_static("1"));
        }
        response
    }
}

impl fmt::Debug for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Refusal")
            .field("answer", &self.answer)
            .field("message", &self.message)
            .field("retry_after_secs", &self.retry_after_secs)
            .field("reason", &self.reason)
            .finish()
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.answer {
            Answer::Code(code) => write!(f, "{code}: {}", self.message),
            Answer::NotHere => write!(f, "not_here: {}", self.message),
        }
    }
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
