//! What a route answers: a JSON model with its headers, or the public error body.
//!
//! Every public error carries the request's ID, `retryable`, `sandbox_ids` on a failed create, and
//! on a retryable `429` or `503` a `Retry-After` of whole seconds (at least 1) with the same wait
//! in `retry_after_ms`. Every public request body enters through the generated model's schema
//! check, then decodes as the model.

use std::time::Duration;

use agentrun_api::validate::Validated;
use agentrun_error::{ErrorBody, ErrorExt, HttpStatus, OperationKind, PublicCode};
use agentrun_identity::SandboxId;
use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::body::Received;
use crate::error::{ApiError, Peer, Result, UnreachableSnafu};

/// `Idempotency-Key`: a mutation's key.
pub const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

/// `Idempotency-Replayed: true` on every answer that replays an earlier request.
pub const IDEMPOTENCY_REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");

/// `RateLimit-Limit`.
pub const RATE_LIMIT_LIMIT: HeaderName = HeaderName::from_static("ratelimit-limit");

/// `RateLimit-Remaining`.
pub const RATE_LIMIT_REMAINING: HeaderName = HeaderName::from_static("ratelimit-remaining");

/// `RateLimit-Reset`.
pub const RATE_LIMIT_RESET: HeaderName = HeaderName::from_static("ratelimit-reset");

/// The wait a retryable answer advises when its cause names none.
pub const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(1);

/// A successful answer: a status, a JSON body and the headers the contract names.
#[derive(Debug)]
pub struct Answer {
    status: StatusCode,
    body: Vec<u8>,
    replayed: bool,
    location: Option<String>,
}

impl Answer {
    /// A JSON answer of `body` with `status`.
    pub fn json<T: Serialize>(status: StatusCode, body: &T) -> Result<Self> {
        let body = serde_json::to_vec(body).map_err(|error| ApiError::Encode {
            what: "answer",
            error,
            location: snafu::location!(),
        })?;
        Ok(Answer {
            status,
            body,
            replayed: false,
            location: None,
        })
    }

    /// `204` with no body.
    pub fn no_content() -> Self {
        Answer {
            status: StatusCode::NO_CONTENT,
            body: Vec::new(),
            replayed: false,
            location: None,
        }
    }

    /// `200` with `body`.
    pub fn ok<T: Serialize>(body: &T) -> Result<Self> {
        Self::json(StatusCode::OK, body)
    }

    /// Marks the answer as a replay of an earlier request.
    pub fn replayed(mut self, replayed: bool) -> Self {
        self.replayed = replayed;
        self
    }

    /// Names the resource or operation a `201` or `202` made.
    pub fn located(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// The answer's status.
    pub fn status(&self) -> StatusCode {
        self.status
    }
}

impl IntoResponse for Answer {
    fn into_response(self) -> Response {
        let mut response = Response::new(Body::from(self.body));
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        if self.replayed {
            headers.insert(IDEMPOTENCY_REPLAYED, HeaderValue::from_static("true"));
        }
        if let Some(location) = self.location
            && let Ok(value) = HeaderValue::from_str(&location)
        {
            headers.insert(header::LOCATION, value);
        }
        response
    }
}

/// The public error answer of `error` for an operation of `kind`.
pub fn error_response(error: &ApiError, kind: OperationKind) -> Response {
    error.note(kind);
    let answer = error.public_answer(kind);
    let wait = (answer.retryable
        && matches!(
            answer.status,
            HttpStatus::TOO_MANY_REQUESTS | HttpStatus::SERVICE_UNAVAILABLE
        ))
    .then(|| error.retry_after().unwrap_or(DEFAULT_RETRY_AFTER));
    let retry_after_secs = wait.map(|wait| wait.as_millis().div_ceil(1000).max(1));
    let ids = error.sandbox_ids();
    let body = ErrorBody {
        code: agentrun_error::BodyCode::Public(answer.code),
        message: error.public_message(kind),
        retryable: answer.retryable,
        request_id: agentrun_telemetry::request_id_or_new().to_string(),
        sandbox_ids: (!ids.is_empty()).then(|| ids.iter().map(ToString::to_string).collect()),
        retry_after_ms: retry_after_secs
            .map(|secs| u64::try_from(secs.saturating_mul(1000)).unwrap_or(u64::MAX)),
        replicated_at_ms: error
            .replicated_at()
            .map(|at| u64::try_from(at).unwrap_or(0)),
        reason: None,
    };
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let mut response = Response::new(Body::from(bytes));
    // For whoever counts the answers.
    response.extensions_mut().insert(answer.code);
    *response.status_mut() =
        StatusCode::from_u16(answer.status.0).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if let Some(secs) = retry_after_secs
        && let Ok(value) = HeaderValue::from_str(&secs.to_string())
    {
        headers.insert(header::RETRY_AFTER, value);
    }
    response
}

/// The answer of a route's result.
pub fn respond(result: Result<Answer>, kind: OperationKind) -> Response {
    match result {
        Ok(answer) => answer.into_response(),
        Err(error) => error_response(&error, kind),
    }
}

/// Decodes a public request body through the generated model's schema check. An empty body is
/// the empty object, for the routes whose body is optional. The bytes end here: a call that waits
/// afterwards holds none of them.
pub fn decode_public<T: Validated + DeserializeOwned>(body: Received) -> Result<T> {
    let bytes = body.bytes();
    let value: serde_json::Value = if bytes.iter().all(u8::is_ascii_whitespace) {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(bytes)
            .map_err(|_| ApiError::refused(PublicCode::InvalidRequest, "the body is not JSON"))?
    };
    decode_public_value(value)
}

/// Decodes a public model from a JSON value through its schema check.
pub fn decode_public_value<T: Validated + DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    if let Err(violation) = T::validate(&value) {
        return Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("the body breaks the {} schema: {violation}", T::NAME),
        ));
    }
    serde_json::from_value(value).map_err(|error| {
        ApiError::refused(
            PublicCode::InvalidRequest,
            format!("the body does not decode as {}: {error}", T::NAME),
        )
    })
}

/// Decodes an internal request body through the generated model's boundary.
pub fn decode_internal<T>(what: &'static str, body: Received) -> Result<T>
where
    T: agentrun_internal_api::validate::Validated + DeserializeOwned,
{
    // A part of the cell that another build wrote hears what is wrong with its words.
    agentrun_internal_api::boundary::from_slice(body.bytes())
        .map_err(|error| ApiError::refused(PublicCode::InvalidRequest, format!("{what}: {error}")))
}

/// Converts a generated model into another generated model of the same JSON shape: the public
/// and internal documents name many of the same types, generated twice.
pub fn same_shape<A: Serialize, B: DeserializeOwned>(what: &'static str, value: &A) -> Result<B> {
    let json = serde_json::to_value(value).map_err(|error| ApiError::Encode {
        what,
        error,
        location: snafu::location!(),
    })?;
    serde_json::from_value(json).map_err(|error| ApiError::Encode {
        what,
        error,
        location: snafu::location!(),
    })
}

/// A document of a sandbox as its node `peer` answered it, as the tenant's model. One that names
/// another sandbox than the one `asked` about may be another tenant's, and is no answer.
pub fn document_of<A: Serialize, B: DeserializeOwned>(
    peer: Peer,
    asked: SandboxId,
    body: &A,
) -> Result<B> {
    let read: serde_json::Value = same_shape("document", body)?;
    let named = read.get("sandbox_id").and_then(serde_json::Value::as_str);
    if named.is_some_and(|named| named != asked.to_string()) {
        return UnreachableSnafu {
            peer,
            reason: "it answered about another sandbox",
            sent: true,
        }
        .fail();
    }
    same_shape("document", &read)
}

#[cfg(test)]
#[path = "answer.test.rs"]
mod tests;
