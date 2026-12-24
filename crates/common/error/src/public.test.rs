use super::*;

#[test]
fn every_code_round_trips_through_its_text() {
    for code in PublicCode::ALL {
        assert_eq!(code.as_str().parse::<PublicCode>(), Ok(*code));
    }
    assert_eq!("Not_Found".parse::<PublicCode>(), Err(UnknownCode));
}

#[test]
fn a_condition_changes_only_its_own_row() {
    assert_eq!(
        PublicCode::SnapshotNotReady.answer_when(Condition::BeingPrepared),
        PublicAnswer {
            code: PublicCode::SnapshotNotReady,
            status: HttpStatus::SERVICE_UNAVAILABLE,
            retryable: true
        }
    );
    assert_eq!(
        PublicCode::CapacityUnavailable
            .answer_when(Condition::TenantQueueFull)
            .status,
        HttpStatus::TOO_MANY_REQUESTS
    );
    assert!(
        PublicCode::LifecycleConflict
            .answer_when(Condition::TransientState)
            .retryable
    );
    // A condition of another row leaves the default answer.
    assert_eq!(
        PublicCode::NotFound.answer_when(Condition::BusyHolder),
        PublicCode::NotFound.answer()
    );
    for code in PublicCode::ALL {
        for condition in code.conditions() {
            assert_ne!(code.answer_when(*condition), code.answer(), "{code}");
        }
    }
}

#[test]
fn every_retryable_429_and_503_is_retryable() {
    for code in PublicCode::ALL {
        let answer = code.answer();
        if answer.status == HttpStatus::SERVICE_UNAVAILABLE {
            assert!(answer.retryable, "{code}");
        }
    }
}

#[test]
fn internal_is_a_defect_under_every_condition() {
    let defect = PublicCode::Internal.answer();
    assert!(!defect.retryable && PublicCode::Internal.conditions().is_empty());
    let away = PublicAnswer::DEPENDENCY_AWAY;
    assert_eq!(
        (away.code, away.retryable),
        (PublicCode::CapacityUnavailable, true)
    );
}
