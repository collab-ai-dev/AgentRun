use super::*;
use crate::public::{HttpStatus, PublicAnswer};

const KINDS: [OperationKind; 3] = [
    OperationKind::Create,
    OperationKind::ReadOfAttempt,
    OperationKind::Other,
];

#[test]
fn every_code_has_a_public_answer_or_a_handler() {
    for code in InternalCode::ALL {
        let answered = KINDS.iter().any(|kind| code.public_answer(*kind).is_some());
        assert_ne!(answered, code.handler().is_some(), "{code}");
    }
}

#[test]
fn every_code_round_trips_through_its_text() {
    for code in InternalCode::ALL {
        assert_eq!(code.as_str().parse::<InternalCode>(), Ok(*code));
    }
}

#[test]
fn the_internal_only_subset_is_not_empty_and_has_no_public_spelling() {
    let internal_only: Vec<_> = InternalCode::ALL
        .iter()
        .filter(|code| code.as_str().parse::<PublicCode>().is_err())
        .collect();
    assert!(internal_only.len() > 20);
    assert!(internal_only.contains(&&InternalCode::StaleInstance));
}

#[test]
fn a_host_fault_answers_a_retryable_code_and_only_a_create_goes_on_elsewhere() {
    let create = InternalCode::VmmFailed
        .public_answer(OperationKind::Create)
        .unwrap();
    assert_eq!(create.code, PublicCode::CapacityUnavailable);
    let other = InternalCode::VmmFailed
        .public_answer(OperationKind::Other)
        .unwrap();
    assert_eq!(other, PublicAnswer::DEPENDENCY_AWAY);
    assert_eq!(other.status, HttpStatus::SERVICE_UNAVAILABLE);
    assert!(other.retryable);
    assert!(InternalCode::VmmFailed.create_retried_elsewhere());
}

#[test]
fn an_application_failure_is_never_retried() {
    let answer = InternalCode::StartFailed
        .public_answer(OperationKind::Create)
        .unwrap();
    assert_eq!(answer.code, PublicCode::InvalidRequest);
    assert!(!answer.retryable);
    assert!(!InternalCode::StartFailed.create_retried_elsewhere());
}

#[test]
fn a_spoiled_build_may_be_asked_for_again() {
    for kind in KINDS {
        let answer = InternalCode::BuildSpoiled.public_answer(kind).unwrap();
        assert!(answer.retryable);
        assert_eq!(answer.status, HttpStatus::SERVICE_UNAVAILABLE);
    }
    // No create meets it.
    assert!(!InternalCode::BuildSpoiled.create_retried_elsewhere());
}

#[test]
fn an_ambiguous_outcome_names_its_operation() {
    assert_eq!(
        InternalCode::Ambiguous
            .public_answer(OperationKind::Create)
            .map(|a| a.code),
        Some(PublicCode::CreateOutcomeAmbiguous)
    );
    assert_eq!(
        InternalCode::Ambiguous
            .public_answer(OperationKind::Other)
            .map(|a| a.code),
        Some(PublicCode::OperationOutcomeAmbiguous)
    );
}

#[test]
fn a_cancelled_attempt_reads_as_absent() {
    assert_eq!(
        InternalCode::AttemptCancelled
            .public_answer(OperationKind::ReadOfAttempt)
            .map(|a| a.code),
        Some(PublicCode::NotFound)
    );
}
