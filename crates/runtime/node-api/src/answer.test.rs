#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::InternalCode as I;
use agentrun_internal_api::models::InternalErrorCode as W;

use super::*;
use crate::error::NodeApiError;

fn row(code: I, kind: OperationKind) -> (W, u16, bool) {
    let answer = node_answer(&NodeApiError::refused(code, "x"), kind);
    (answer.code, answer.status.as_u16(), answer.retryable)
}

#[test]
fn every_internal_code_answers_its_row_of_the_node_table() {
    let other = OperationKind::Other;
    assert_eq!(
        row(I::InvalidRequest, other),
        (W::InvalidRequest, 400, false)
    );
    assert_eq!(row(I::StartFailed, other), (W::InvalidRequest, 400, false));
    assert_eq!(
        row(I::Unsupported, other),
        (W::UnsupportedCombination, 400, false)
    );
    assert_eq!(
        row(I::NodeInfeasible, other),
        (W::UnsupportedCombination, 409, false)
    );
    assert_eq!(row(I::Conflict, other), (W::LifecycleConflict, 409, false));
    assert_eq!(row(I::StaleRun, other), (W::LifecycleConflict, 409, false));
    assert_eq!(
        row(I::StaleInstance, other),
        (W::LifecycleConflict, 409, false)
    );
    assert_eq!(
        row(I::IdempotencyConflict, other),
        (W::IdempotencyConflict, 409, false)
    );
    assert_eq!(
        row(I::CapacityUnavailable, other),
        (W::CapacityUnavailable, 503, true)
    );
    assert_eq!(
        row(I::BudgetExhausted, other),
        (W::CapacityUnavailable, 503, true)
    );
    assert_eq!(row(I::WarmCeiling, other), (W::WarmCeiling, 503, true));
    assert_eq!(
        row(I::RequestDeadlineExceeded, other),
        (W::AttemptExpired, 409, false)
    );
    assert_eq!(
        row(I::AttemptCancelled, other),
        (W::AttemptCancelled, 409, false)
    );
    assert_eq!(
        row(I::ArtifactUnavailable, other),
        (W::ArtifactUnavailable, 503, true)
    );
    assert_eq!(
        row(I::RemoteUnavailable, other),
        (W::ArtifactUnavailable, 503, true)
    );
    assert_eq!(
        row(I::NetworkUnavailable, other),
        (W::OwnerUnavailable, 503, true)
    );
    assert_eq!(
        row(I::MountsUnreconciled, other),
        (W::OwnerUnavailable, 503, true)
    );
    assert_eq!(
        row(I::ArchiveSettling, other),
        (W::OwnerUnavailable, 503, true)
    );
    assert_eq!(row(I::StoreFailed, other), (W::OwnerUnavailable, 503, true));
    assert_eq!(
        row(I::GuestNotReady, other),
        (W::OperationOutcomeAmbiguous, 503, true)
    );
    assert_eq!(
        row(I::Ambiguous, other),
        (W::OperationOutcomeAmbiguous, 500, false)
    );
    assert_eq!(row(I::NoWarm, other), (W::NoWarm, 409, false));
    assert_eq!(row(I::NotHeld, other), (W::NotFound, 404, false));
    assert_eq!(row(I::NodeTagTaken, other), (W::NodeTagTaken, 409, false));
}

#[test]
fn a_create_answers_its_host_faults_as_capacity_and_its_doubt_as_create_ambiguous() {
    let create = OperationKind::Create;
    assert_eq!(
        row(I::VmmFailed, create),
        (W::CapacityUnavailable, 503, true)
    );
    assert_eq!(
        row(I::StoreFailed, create),
        (W::CapacityUnavailable, 503, true)
    );
    assert_eq!(
        row(I::RemoteUnavailable, create),
        (W::CapacityUnavailable, 503, true)
    );
    assert_eq!(
        row(I::NetworkUnavailable, create),
        (W::CapacityUnavailable, 503, true)
    );
    // A guest that never came up: another try boots the same one.
    assert_eq!(
        row(I::GuestNotReady, create),
        (W::SandboxNotReady, 422, false)
    );
    // An artifact that cannot be read now is no host fault: the create answers it as it is.
    assert_eq!(
        row(I::ArtifactUnavailable, create),
        (W::ArtifactUnavailable, 503, true)
    );
    assert_eq!(
        row(I::Ambiguous, create),
        (W::CreateOutcomeAmbiguous, 500, false)
    );
    assert_eq!(row(I::VmmFailed, OperationKind::Other).1, 500);
}

#[test]
fn every_internal_code_has_a_row() {
    for code in I::ALL {
        for kind in [OperationKind::Create, OperationKind::Other] {
            let (_, status, retryable) = row(*code, kind);
            assert!((400..600).contains(&status), "{code}");
            assert_eq!(retryable, status >= 500 && retryable, "{code}");
        }
    }
}

#[test]
fn a_public_code_answers_as_its_own_row() {
    let answer = node_answer(&NodeApiError::not_found("x"), OperationKind::Other);
    assert_eq!(
        (answer.code, answer.status.as_u16(), answer.retryable),
        (W::NotFound, 404, false)
    );
    let answer = node_answer(
        &crate::error::NotServingSnafu { phase: "inventory" }.build(),
        OperationKind::Other,
    );
    assert_eq!(answer.code, W::OwnerUnavailable);
    assert_eq!(answer.status.as_u16(), 503);
    assert_eq!(answer.retry_after, Some(Duration::from_secs(1)));
}

#[test]
fn a_retryable_answer_carries_retry_after_in_whole_seconds_at_least_one() {
    let mut headers = HeaderMap::new();
    set_retry_after(&mut headers, Duration::from_millis(250));
    assert_eq!(headers[RETRY_AFTER], "1");
    set_retry_after(&mut headers, Duration::from_millis(2_001));
    assert_eq!(headers[RETRY_AFTER], "3");
    set_retry_after(&mut headers, Duration::ZERO);
    assert_eq!(headers[RETRY_AFTER], "1");
    let answer = node_answer(
        &NodeApiError::refused(I::Conflict, "x"),
        OperationKind::Other,
    );
    assert_eq!(answer.retry_after, None);
}

#[test]
fn the_wire_body_holds_the_answer() {
    let answer = node_answer(
        &NodeApiError::refused(I::Conflict, "the row"),
        OperationKind::Other,
    );
    let id = agentrun_identity::Uuid::now_v7();
    let body = answer.body(id);
    assert_eq!(body.code, W::LifecycleConflict);
    assert_eq!(body.message, "the row");
    assert_eq!(body.request_id, id);
    let value = serde_json::to_value(&body).unwrap();
    use agentrun_internal_api::validate::Validated;
    InternalError::validate(&value).unwrap();
}

#[test]
fn a_public_answer_names_the_public_code() {
    let (status, body) = public_answer(
        &NodeApiError::refused(I::NodeInfeasible, "x"),
        OperationKind::Create,
    );
    assert_eq!(status.as_u16(), 503);
    assert_eq!(body.code, BodyCode::Public(PublicCode::CapacityUnavailable));
    assert!(body.retryable);
    assert_eq!(body.retry_after_ms, Some(1_000));
    let (status, body) =
        public_answer(&NodeApiError::refused(I::NoWarm, "x"), OperationKind::Other);
    assert_eq!(
        status.as_u16(),
        500,
        "a code that never reaches a client answers internal"
    );
    assert_eq!(body.code, BodyCode::Public(PublicCode::Internal));
}
