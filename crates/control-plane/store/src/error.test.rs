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

/// The callers act on the status, on the code and on whether to ask again.
#[test]
fn refusals_answer_their_codes() {
    use InternalErrorCode as Code;
    use Refusal as R;
    // A limit of a tenant and a conflict do not move by asking again; room in the cell comes back
    // when somebody else lets go of some.
    let of = |refusal| match refusal {
        R::InvalidRequest => (400, Code::InvalidRequest, false),
        R::Unauthenticated => (401, Code::Unauthenticated, false),
        R::Forbidden => (403, Code::Forbidden, false),
        R::NotFound => (404, Code::NotFound, false),
        R::LifecycleConflict => (409, Code::LifecycleConflict, false),
        R::IdempotencyConflict => (409, Code::IdempotencyConflict, false),
        R::OperationSuperseded => (409, Code::OperationSuperseded, false),
        R::AnchorSuperseded => (409, Code::AnchorSuperseded, false),
        R::AuthEpochConflict => (409, Code::AuthEpochConflict, false),
        R::NodeTagConflict => (409, Code::NodeTagConflict, false),
        R::NodeTagTaken => (409, Code::NodeTagTaken, false),
        R::RevisionGap => (409, Code::RevisionGap, false),
        R::Gone => (410, Code::Gone, false),
        R::QuotaExceeded => (429, Code::QuotaExceeded, false),
        R::CapacityUnavailable => (503, Code::CapacityUnavailable, true),
    };
    let all = [
        R::InvalidRequest,
        R::Unauthenticated,
        R::Forbidden,
        R::NotFound,
        R::LifecycleConflict,
        R::IdempotencyConflict,
        R::OperationSuperseded,
        R::AnchorSuperseded,
        R::AuthEpochConflict,
        R::NodeTagConflict,
        R::NodeTagTaken,
        R::RevisionGap,
        R::Gone,
        R::QuotaExceeded,
        R::CapacityUnavailable,
    ];
    for refusal in all {
        let error = refused(refusal);
        let (status, code, retryable) = of(refusal);
        assert_eq!(error.http_status(), status, "{refusal:?}");
        assert_eq!(error.wire_code(), code, "{refusal:?}");
        assert_eq!(error.retryable(), retryable, "{refusal:?}");
        assert_eq!(error.refusal(), Some(refusal));
        assert!(!error.reruns(), "{refusal:?}");
    }
}
