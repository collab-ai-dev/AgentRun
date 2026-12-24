use agentrun_error::{ErrorExt, StatusCode};
use agentrun_internal_api::models::InternalErrorCode;

use super::*;

fn refused(refusal: Refusal) -> StoreError {
    refuse::<()>(refusal, "refused").unwrap_err()
}

#[test]
fn store_failures_answer_503_retryable_and_only_two_run_again() {
    let failures = [
        UnavailableSnafu { reason: "down" }.build(),
        ContendedSnafu { reason: "deadlock" }.build(),
        TimedOutSnafu { reason: "lock" }.build(),
        CommitUnknownSnafu { reason: "lost" }.build(),
        OverloadedSnafu.build(),
        PanickedSnafu.build(),
    ];
    for error in &failures {
        assert_eq!(error.http_status(), 503, "{error:?}");
        assert!(error.retryable());
        assert_eq!(error.wire_code(), InternalErrorCode::Internal);
        assert!(error.is_retryable());
    }
    let reruns: Vec<bool> = failures.iter().map(StoreError::reruns).collect();
    assert_eq!(reruns, [true, true, false, false, false, false]);
}

#[test]
fn a_backend_error_answers_500_and_is_not_retried() {
    let error = BackendSnafu { reason: "syntax" }.build();
    assert_eq!(error.http_status(), 500);
    assert!(!error.retryable());
    assert!(!error.reruns());
    assert!(matches!(error.status_code(), StatusCode::Public(_)));
}

#[test]
fn refusals_answer_their_codes() {
    let cases = [
        (
            Refusal::InvalidRequest,
            400,
            InternalErrorCode::InvalidRequest,
        ),
        (Refusal::Forbidden, 403, InternalErrorCode::Forbidden),
        (Refusal::NotFound, 404, InternalErrorCode::NotFound),
        (
            Refusal::AnchorSuperseded,
            409,
            InternalErrorCode::AnchorSuperseded,
        ),
        (
            Refusal::AuthEpochConflict,
            409,
            InternalErrorCode::AuthEpochConflict,
        ),
        (
            Refusal::IdempotencyConflict,
            409,
            InternalErrorCode::IdempotencyConflict,
        ),
        (Refusal::Gone, 410, InternalErrorCode::Gone),
        (
            Refusal::QuotaExceeded,
            429,
            InternalErrorCode::QuotaExceeded,
        ),
        (
            Refusal::CapacityUnavailable,
            503,
            InternalErrorCode::CapacityUnavailable,
        ),
        (Refusal::NodeTagTaken, 409, InternalErrorCode::NodeTagTaken),
    ];
    for (refusal, status, code) in cases {
        let error = refused(refusal);
        assert_eq!(error.http_status(), status);
        assert_eq!(error.wire_code(), code);
        assert_eq!(error.refusal(), Some(refusal));
        assert!(!error.reruns());
    }
    // A tenant's limit does not move by asking again.
    assert!(!refused(Refusal::QuotaExceeded).retryable());
    assert!(!refused(Refusal::Gone).retryable());
    // Room in the cell comes back when somebody else lets go of some.
    assert!(refused(Refusal::CapacityUnavailable).retryable());
}
