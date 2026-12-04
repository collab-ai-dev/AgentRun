use agentrun_error::ErrorExt;
use agentrun_internal_api::models::InternalErrorCode;

use super::*;

#[test]
fn a_refusal_is_answered_and_carries_its_code() {
    let e = CallError::refused("x", 409, InternalErrorCode::LifecycleConflict, "no");
    assert!(e.answered());
    assert!(!e.unknown());
    assert!(e.is(InternalErrorCode::LifecycleConflict));
    assert_eq!(e.status(), Some(409));
    assert!(e.is_final());
    assert_eq!(e.http_status().0, 409);
}

#[test]
fn no_answer_is_unknown_and_retryable() {
    let e = CallError::transport("x", "reset");
    assert!(e.unknown());
    assert_eq!(e.code(), None);
    assert!(!e.is_final());
    assert!(e.is_retryable());
}

#[test]
fn a_server_refusal_is_not_final() {
    let e = CallError::refused("x", 503, InternalErrorCode::CapacityUnavailable, "busy");
    assert!(!e.is_final());
    assert!(e.body().is_some_and(|b| b.retryable));
}
