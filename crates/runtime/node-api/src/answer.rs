//! Answers: the node's wire answer of an error on the node control and admin routes, the public
//! error body of an error on the standalone public routes, and the JSON success answers.
//!
//! A node answers an error as `{code, message, public_detail, retryable, request_id}`, with
//! `Retry-After` in whole seconds, at least 1, on a retryable one. The message is for the
//! operator; the detail, where there is one, is what the tenant reads. The code and status follow
//! the error's closed code: an internal code by the node's table, a public code as its own row
//! says.

use std::time::Duration;

use agentrun_error::{
    BodyCode, ErrorBody, ErrorExt, InternalCode, OperationKind, PUBLIC_DETAIL_MAX, PublicCode,
    StatusCode, bounded,
};
use agentrun_internal_api::models::{InternalError, InternalErrorCode};
use axum::response::{IntoResponse, Response};
use http::header::{CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use http::{HeaderMap, HeaderName};
use serde::Serialize;

/// The header that marks an answer replaying an earlier request of its operation.
pub const IDEMPOTENCY_REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");

/// The wait a retryable answer advises where its error names none.
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(1);

/// The node's wire answer of an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireAnswer {
    /// The HTTP status.
    pub status: http::StatusCode,
    /// The code the body carries.
    pub code: InternalErrorCode,
    /// Whether the same request may succeed later.
    pub retryable: bool,
    /// The wait `Retry-After` advises, on a retryable answer.
    pub retry_after: Option<Duration>,
    /// The text for the operator.
    pub message: String,
    /// The text for the tenant.
    pub public_detail: Option<String>,
}

fn status(code: u16) -> http::StatusCode {
    http::StatusCode::from_u16(code).unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR)
}

/// The internal error code spelled like a public code; `internal` for one the body has no
/// spelling of.
fn code_of(public: PublicCode) -> InternalErrorCode {
    serde_json::from_value(serde_json::Value::String(public.as_str().to_owned()))
        .unwrap_or(InternalErrorCode::Internal)
}

/// The code, status and retryability of an internal code on the wire.
fn internal_row(
    code: InternalCode,
    kind: OperationKind,
    retryable: bool,
) -> (InternalErrorCode, u16, bool) {
    use InternalCode as I;
    use InternalErrorCode as W;
    let create = kind == OperationKind::Create;
    match code {
        I::InvalidRequest | I::StartFailed => (W::InvalidRequest, 400, false),
        I::Unsupported | I::WireMismatch => (W::UnsupportedCombination, 400, false),
        I::Infeasible | I::NodeInfeasible | I::NotRestorable => {
            (W::UnsupportedCombination, 409, false)
        }
        I::Conflict | I::StaleRun | I::StaleInstance | I::ChainFull | I::ArchiveInFlight => {
            (W::LifecycleConflict, 409, false)
        }
        I::AnchorSuperseded => (W::AnchorSuperseded, 409, false),
        I::IdempotencyConflict => (W::IdempotencyConflict, 409, false),
        I::CapacityUnavailable | I::DiskFull | I::RootFull | I::BudgetExhausted => {
            (W::CapacityUnavailable, 503, true)
        }
        I::WarmCeiling => (W::WarmCeiling, 503, true),
        I::RequestDeadlineExceeded | I::AttemptExpired => (W::AttemptExpired, 409, false),
        I::AttemptCancelled | I::Cancelled => (W::AttemptCancelled, 409, false),
        // An artifact that cannot be read now is the artifact's answer on every operation; a
        // remote process or a backing that failed is a create's host fault, which another node
        // may serve.
        I::ArtifactUnavailable => (W::ArtifactUnavailable, 503, true),
        I::RemoteUnavailable | I::BackingFailed => {
            if create {
                (W::CapacityUnavailable, 503, true)
            } else {
                (W::ArtifactUnavailable, 503, true)
            }
        }
        // Another node may have the network that this one cannot give.
        I::NetworkUnavailable if create => (W::CapacityUnavailable, 503, true),
        I::NetworkUnavailable | I::MountsUnreconciled | I::ArchiveSettling => {
            (W::OwnerUnavailable, 503, true)
        }
        I::StoreFailed => {
            if create {
                (W::CapacityUnavailable, 503, true)
            } else {
                (W::OwnerUnavailable, 503, true)
            }
        }
        I::VmmFailed => {
            if create {
                (W::CapacityUnavailable, 503, true)
            } else {
                (W::Internal, 500, retryable)
            }
        }
        // Its VM ended with the create: another try boots the same guest.
        I::GuestNotReady if create => (W::SandboxNotReady, 422, false),
        I::GuestNotReady => (W::OperationOutcomeAmbiguous, 503, true),
        // Nothing was captured, and the next build boots another guest.
        I::BuildSpoiled => (W::CapacityUnavailable, 503, true),
        I::Ambiguous => {
            if create {
                (W::CreateOutcomeAmbiguous, 500, false)
            } else {
                (W::OperationOutcomeAmbiguous, 500, false)
            }
        }
        I::NoWarm => (W::NoWarm, 409, false),
        I::StockHeld => (W::StockHeld, 409, false),
        I::WarmNotReady => (W::WarmNotReady, 503, true),
        I::NotHere => (W::NotHere, 404, false),
        I::NotHeld | I::DiskVersionNotFound => (W::NotFound, 404, false),
        I::NodeRegistrationRequired => (W::NodeRegistrationRequired, 409, false),
        I::NodeTagConflict => (W::NodeTagConflict, 409, false),
        I::NodeTagTaken => (W::NodeTagTaken, 409, false),
        I::AuthEpochConflict => (W::AuthEpochConflict, 409, false),
    }
}

/// The node's wire answer of `error`, met by an operation of `kind`.
pub fn node_answer(error: &dyn ErrorExt, kind: OperationKind) -> WireAnswer {
    let (code, status_code, retryable) = match error.status_code() {
        StatusCode::Internal(code) => internal_row(code, kind, error.is_retryable()),
        StatusCode::Public(answer) => (
            code_of(answer.code),
            answer.status.0,
            answer.retryable || error.is_retryable() && answer.status.0 >= 500,
        ),
    };
    let retry_after = retryable.then(|| error.retry_after().unwrap_or(DEFAULT_RETRY_AFTER));
    WireAnswer {
        status: status(status_code),
        code,
        retryable,
        retry_after,
        message: error.to_string(),
        public_detail: error
            .public_detail()
            .map(|text| bounded(&text, PUBLIC_DETAIL_MAX).to_owned()),
    }
}

impl WireAnswer {
    /// The internal error body of this answer.
    pub fn body(&self, request_id: agentrun_identity::Uuid) -> InternalError {
        InternalError {
            code: self.code,
            message: self.message.clone(),
            public_detail: self.public_detail.clone(),
            retryable: self.retryable,
            request_id,
        }
    }

    /// The HTTP answer.
    pub fn into_response(self) -> Response {
        let body = self.body(request_id());
        let mut response = json(self.status, &body);
        if let Some(wait) = self.retry_after {
            set_retry_after(response.headers_mut(), wait);
        }
        response
    }
}

/// The public answer of `error` met by an operation of `kind`: the error body with the status
/// of its public code. A code that never reaches a client answers `internal`.
pub fn public_answer(error: &dyn ErrorExt, kind: OperationKind) -> (http::StatusCode, ErrorBody) {
    let answer = error
        .status_code()
        .public_answer(kind)
        .unwrap_or_else(|| PublicCode::Internal.answer());
    let retryable = answer.retryable;
    let retry_after = retryable.then(|| error.retry_after().unwrap_or(DEFAULT_RETRY_AFTER));
    let body = ErrorBody {
        code: BodyCode::Public(answer.code),
        message: error.to_string(),
        retryable,
        request_id: request_id().to_string(),
        sandbox_ids: None,
        retry_after_ms: retry_after.map(|wait| u64::try_from(wait.as_millis()).unwrap_or(u64::MAX)),
        replicated_at_ms: None,
        reason: None,
    };
    (status(answer.status.0), body)
}

/// The HTTP answer of a public error.
pub(crate) fn public_response(error: &dyn ErrorExt, kind: OperationKind) -> Response {
    let (status, body) = public_answer(error, kind);
    let wait = body.retry_after_header_secs();
    let mut response = json(status, &body);
    if let Some(secs) = wait {
        set_retry_after(response.headers_mut(), Duration::from_secs(secs));
    }
    response
}

fn set_retry_after(headers: &mut HeaderMap, wait: Duration) {
    let secs = wait.as_millis().div_ceil(1_000).max(1);
    if let Ok(value) = HeaderValue::from_str(&secs.to_string()) {
        headers.insert(RETRY_AFTER, value);
    }
}

/// The ID of the request this task serves.
pub(crate) fn request_id() -> agentrun_identity::Uuid {
    let id = agentrun_telemetry::request_id_or_new();
    id.uuid()
}

/// A JSON answer.
pub(crate) fn json<T: Serialize>(status: http::StatusCode, body: &T) -> Response {
    match serde_json::to_vec(body) {
        Ok(bytes) => (
            status,
            [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            bytes,
        )
            .into_response(),
        Err(_) => http::StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// A JSON answer that may replay an earlier request.
pub(crate) fn replayable<T: Serialize>(
    status: http::StatusCode,
    body: &T,
    replayed: bool,
) -> Response {
    let mut response = json(status, body);
    if replayed {
        response
            .headers_mut()
            .insert(IDEMPOTENCY_REPLAYED, HeaderValue::from_static("true"));
    }
    response
}

#[cfg(test)]
#[path = "answer.test.rs"]
mod tests;
