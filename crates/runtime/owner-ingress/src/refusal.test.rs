use agentrun_error::{DataPlaneCode, ErrorBody};
use agentrun_identity::RequestId;
use http::StatusCode;
use http_body_util::BodyExt;

use super::*;

async fn body_of(
    response: http::Response<crate::body::Body>,
) -> (http::response::Parts, bytes::Bytes) {
    let (parts, body) = response.into_parts();
    (parts, body.collect().await.unwrap().to_bytes())
}

#[tokio::test]
async fn not_here_is_a_marked_421_with_no_body() {
    let (parts, body) = body_of(Refusal::not_here().into_response(RequestId::new_v7())).await;
    assert_eq!(parts.status, StatusCode::MISDIRECTED_REQUEST);
    assert_eq!(parts.headers.get(NOT_HERE_HEADER).unwrap(), "1");
    assert!(body.is_empty());
}

#[tokio::test]
async fn a_code_answers_the_native_body_with_its_retry_after() {
    let refusal = Refusal::unavailable(RefusalReason::State, "busy");
    let id = RequestId::new_v7();
    let (parts, body) = body_of(refusal.into_response(id)).await;
    assert_eq!(parts.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(parts.headers.get(http::header::RETRY_AFTER).unwrap(), "1");
    assert!(parts.headers.get(NOT_HERE_HEADER).is_none());
    let body: ErrorBody = serde_json::from_slice(&body).unwrap();
    assert_eq!(body.code.as_str(), "owner_unavailable");
    assert!(body.retryable);
    assert_eq!(body.retry_after_ms, Some(1_000));
    assert_eq!(body.request_id, id.to_string());
}

#[test]
fn only_a_retryable_code_takes_another_retry_after() {
    let refusal = Refusal::unavailable(RefusalReason::Guest, "x").with_retry_after_secs(7);
    assert_eq!(refusal.retry_after_secs(), Some(7));
    let zero = Refusal::unavailable(RefusalReason::Guest, "x").with_retry_after_secs(0);
    assert_eq!(zero.retry_after_secs(), Some(1));
    let fixed = Refusal::code(
        DataPlaneCode::ExplicitResumeRequired,
        RefusalReason::State,
        "x",
    )
    .with_retry_after_secs(5);
    assert_eq!(fixed.retry_after_secs(), None);
    assert_eq!(fixed.status(), StatusCode::CONFLICT);
}

#[test]
fn every_data_plane_code_has_its_status() {
    for code in DataPlaneCode::ALL {
        let refusal = Refusal::code(*code, RefusalReason::Request, "x");
        assert_eq!(refusal.status().as_u16(), code.status().0);
        assert_eq!(refusal.data_plane_code(), Some(*code));
    }
}
