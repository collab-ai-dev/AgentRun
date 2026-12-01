use std::time::Duration;

use agentrun_error::{ErrorExt, HttpStatus, InternalCode, PublicCode, StatusCode};

use super::*;

#[test]
fn a_refusal_keeps_its_internal_code() {
    let error = CallError::refused("a decision", 409, "conflict", "moved", false);
    assert_eq!(error.refusal_code(), Some("conflict"));
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
}

#[test]
fn a_refusal_with_a_public_code_keeps_its_retryability() {
    let error = CallError::refused("a record", 409, "lifecycle_conflict", "unfinished", true);
    let StatusCode::Public(answer) = error.status_code() else {
        panic!("a public code stays public");
    };
    assert_eq!(answer.code, PublicCode::LifecycleConflict);
    assert!(answer.retryable);
}

#[test]
fn a_call_with_no_answer_is_a_retryable_dependency_fault() {
    let error = CallError::timed_out("a hold", Duration::from_secs(10));
    assert!(error.is_retryable());
    assert_eq!(error.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    assert_eq!(error.refusal_code(), None);
}

#[test]
fn an_unknown_code_is_internal() {
    let error = CallError::refused("a purge", 500, "no_such_code", "", false);
    assert!(!error.is_retryable());
}

#[test]
fn a_lost_tenure_is_a_conflict() {
    let error = TenureLostSnafu {
        origin: "o1",
        holder: "c2",
        fence: 8u64,
    }
    .build();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
    assert!(error.to_string().contains("fence 8"), "{error}");
}
