use agentrun_error::{OperationKind, PublicCode};
use axum::body::to_bytes;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};

use super::*;

#[test]
fn an_idempotency_key_is_required_and_checked() {
    let mut headers = HeaderMap::new();
    let missing = idempotency_key(&headers).unwrap_err();
    assert_eq!(
        missing.public_code(OperationKind::Other),
        PublicCode::InvalidRequest
    );
    headers.insert(IDEMPOTENCY_KEY, HeaderValue::from_static("key-1"));
    assert_eq!(idempotency_key(&headers).unwrap().as_str(), "key-1");
    headers.insert(IDEMPOTENCY_KEY, HeaderValue::from_static("has space"));
    assert!(idempotency_key(&headers).is_err());
}

#[tokio::test]
async fn a_limited_request_answers_429_with_its_headers() {
    let decision = RateDecision {
        verdict: RateVerdict::Limited {
            retry_after_secs: 4,
        },
        headers: Some(RateHeaders {
            limit: 5,
            remaining: 0,
            reset_secs: 4,
        }),
    };
    let response = rate_limited(decision, OperationKind::Other).unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "4");
    assert_eq!(response.headers()[RATE_LIMIT_LIMIT], "5");
    assert_eq!(response.headers()[RATE_LIMIT_REMAINING], "0");
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap()).unwrap();
    assert_eq!(body["code"], "rate_limited");
    assert_eq!(body["retry_after_ms"], 4_000);
    assert!(rate_limited(RateDecision::UNLIMITED, OperationKind::Other).is_none());
}

#[tokio::test]
async fn an_internal_route_answers_the_internal_body() {
    let response = internal_error(&ApiError::refused(PublicCode::Forbidden, "no"));
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = internal_error(&ApiError::refused(PublicCode::OwnerUnavailable, "later"));
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::RETRY_AFTER], "1");
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap()).unwrap();
    assert_eq!(body["code"], "owner_unavailable");
    let response = internal_error(&ApiError::refused(PublicCode::RateLimited, "x"));
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap()).unwrap();
    assert_eq!(body["code"], "internal", "a code the internal set lacks");
}

/// A peer decides by the code: one that comes out as `internal` sends its operator to look for a
/// fault of this server.
#[test]
fn every_public_code_but_the_rate_limit_has_its_internal_one() {
    for code in PublicCode::ALL.iter().copied() {
        let lost = internal_code(code) == InternalErrorCode::Internal;
        let expected = matches!(code, PublicCode::Internal | PublicCode::RateLimited);
        assert_eq!(lost, expected, "{code:?}");
    }
    assert_eq!(
        internal_code(PublicCode::SandboxNotReady),
        InternalErrorCode::WarmNotReady
    );
}

#[test]
fn a_verb_splits_from_its_segment() {
    assert_eq!(split_verb("ar1-x:pause"), Some(("ar1-x", "pause")));
    assert_eq!(split_verb("plain"), None);
}
