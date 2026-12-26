use agentrun_error::{Condition, HttpStatus, PublicAnswer, PublicCode};

use super::e2b_status;

/// The matrix, row by row: every public code with the E2B status of its default answer.
const ROWS: &[(PublicCode, u16)] = &[
    (PublicCode::InvalidRequest, 400),
    (PublicCode::UnsupportedCombination, 400),
    (PublicCode::Unauthenticated, 401),
    (PublicCode::Forbidden, 403),
    (PublicCode::NotFound, 404),
    (PublicCode::LifecycleConflict, 409),
    (PublicCode::IdempotencyConflict, 409),
    (PublicCode::OperationSuperseded, 409),
    (PublicCode::ExplicitResumeRequired, 409),
    (PublicCode::RevisionGap, 409),
    (PublicCode::SnapshotNotReady, 409),
    (PublicCode::NotCapturable, 400),
    (PublicCode::Gone, 404),
    (PublicCode::SandboxNotReady, 500),
    (PublicCode::QuotaExceeded, 429),
    (PublicCode::RateLimited, 429),
    (PublicCode::CapacityUnavailable, 503),
    (PublicCode::OwnerUnavailable, 503),
    (PublicCode::Restoring, 503),
    (PublicCode::ArtifactUnavailable, 503),
    (PublicCode::SnapshotNotRestorable, 409),
    (PublicCode::PublicationFailed, 500),
    (PublicCode::CreateOutcomeAmbiguous, 500),
    (PublicCode::OperationOutcomeAmbiguous, 500),
    (PublicCode::Internal, 500),
];

#[test]
fn every_public_code_has_its_row() {
    assert_eq!(ROWS.len(), PublicCode::ALL.len());
    for code in PublicCode::ALL {
        let row = ROWS.iter().find(|(c, _)| c == code);
        let Some((_, status)) = row else {
            panic!("{code} has no row");
        };
        assert_eq!(e2b_status(code.answer()), *status, "{code}");
    }
}

#[test]
fn capacity_answers_429_only_when_the_tenant_queue_is_full() {
    let full = PublicCode::CapacityUnavailable.answer_when(Condition::TenantQueueFull);
    assert_eq!(full.status, HttpStatus::TOO_MANY_REQUESTS);
    assert_eq!(e2b_status(full), 429);
    assert_eq!(e2b_status(PublicCode::CapacityUnavailable.answer()), 503);
}

#[test]
fn a_conditional_native_status_does_not_move_the_e2b_status() {
    // `snapshot_not_ready` is 503 natively while the checkpoint is prepared; E2B answers 409 either way.
    let prepared = PublicCode::SnapshotNotReady.answer_when(Condition::BeingPrepared);
    assert_eq!(prepared.status, HttpStatus::SERVICE_UNAVAILABLE);
    assert_eq!(e2b_status(prepared), 409);
    // What the cell needs and does not answer is 503 in both, and a defect is 500 in both.
    assert_eq!(e2b_status(PublicAnswer::DEPENDENCY_AWAY), 503);
    assert_eq!(e2b_status(PublicCode::Internal.answer()), 500);
    // A busy holder makes `not_capturable` retryable; a pause must still raise in the SDK.
    let busy = PublicCode::NotCapturable.answer_when(Condition::BusyHolder);
    assert_eq!(e2b_status(busy), 400);
    let transient = PublicCode::LifecycleConflict.answer_when(Condition::TransientState);
    assert_eq!(e2b_status(transient), 409);
}

#[test]
fn the_status_depends_on_the_code_not_on_a_forged_status() {
    let answer = PublicAnswer {
        code: PublicCode::NotFound,
        status: HttpStatus::GONE,
        retryable: false,
    };
    assert_eq!(e2b_status(answer), 404);
}
