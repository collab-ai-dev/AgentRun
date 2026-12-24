use agentrun_error::{DataPlaneCode, ErrorBody, ErrorExt};
use agentrun_identity::RequestId;
use http_body_util::BodyExt;

use super::*;
use crate::admission::AdmissionBound;

async fn body(response: Response<Full<Bytes>>) -> (u16, Option<String>, ErrorBody) {
    let status = response.status().as_u16();
    let retry = response
        .headers()
        .get(RETRY_AFTER)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, retry, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn every_answer_carries_its_code_status_and_retryability() {
    let cases: Vec<(RequestError, DataPlaneCode)> = vec![
        (
            RequestError::malformed("two Host headers"),
            DataPlaneCode::InvalidIngressRequest,
        ),
        (NoTicketSnafu.build(), DataPlaneCode::InvalidCapability),
        (
            SdkPortSnafu { port: 49983u16 }.build(),
            DataPlaneCode::SdkPortNeedsSdkOrigin,
        ),
        (
            ConnectionLimitSnafu {
                bound: AdmissionBound::Tenant,
            }
            .build(),
            DataPlaneCode::ConnectionLimit,
        ),
        (NotFoundSnafu.build(), DataPlaneCode::NotFound),
        (OwnerUnresolvedSnafu.build(), DataPlaneCode::OwnerUnresolved),
        (GoneSnafu.build(), DataPlaneCode::Gone),
        (
            RequestError::owner_unavailable("draining"),
            DataPlaneCode::OwnerUnavailable,
        ),
        (
            RequestError::outcome_unknown("no answer", &Method::POST),
            DataPlaneCode::OutcomeUnknown,
        ),
    ];
    for (error, code) in cases {
        assert_eq!(error.data_plane_code(), code);
        assert_eq!(error.http_status(), code.status());
        let id = RequestId::new_v7();
        let (status, retry, body) = body(error.answer(id)).await;
        assert_eq!(status, code.status().0);
        // The text is the contract: a code shared with the public table decodes as public.
        assert_eq!(body.code.as_str(), BodyCode::DataPlane(code).as_str());
        assert_eq!(body.retryable, code.retryable());
        assert_eq!(body.request_id, id.to_string());
        if code.retryable() {
            assert_eq!(retry.as_deref(), Some("1"), "{code}");
            assert_eq!(body.retry_after_ms, Some(1000));
            assert!(error.is_retryable());
        } else {
            assert_eq!(retry, None, "{code}");
            assert_eq!(body.retry_after_ms, None);
        }
    }
}

#[tokio::test]
async fn an_unknown_outcome_may_be_asked_for_again_only_for_a_safe_method() {
    for (method, retryable) in [
        (Method::GET, true),
        (Method::HEAD, true),
        (Method::OPTIONS, true),
        (Method::POST, false),
        (Method::PUT, false),
        (Method::DELETE, false),
    ] {
        let error = RequestError::outcome_unknown("no answer", &method);
        assert_eq!(error.is_retryable(), retryable, "{method}");
        let (status, retry, body) = body(error.answer(RequestId::new_v7())).await;
        assert_eq!(status, 504);
        assert_eq!(body.code.as_str(), "outcome_unknown");
        assert_eq!(body.retryable, retryable, "{method}");
        assert_eq!(retry.is_some(), retryable, "{method}");
    }
}

#[test]
fn an_api_refusal_keeps_its_code_and_wait() {
    let error = ApiError::refused(
        InternalErrorCode::Restoring,
        503,
        Some(Duration::from_secs(3)),
    );
    assert_eq!(error.retry_after(), Some(Duration::from_secs(3)));
    assert!(error.to_string().contains("restoring"));
    let error = ApiError::unavailable("timed out");
    assert!(error.is_retryable());
}
