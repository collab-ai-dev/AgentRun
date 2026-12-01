use super::*;

#[test]
fn an_attempt_with_nothing_against_it_passes() {
    assert!(check_start(&StartAttempt::default(), 1_000).is_ok());
}

#[test]
fn a_cancelled_attempt_is_refused() {
    let attempt = StartAttempt {
        cancelled: true,
        ..StartAttempt::default()
    };
    let refusal = check_start(&attempt, 0).unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CreateCancelled);
}

#[test]
fn an_attempt_is_refused_only_past_its_not_after() {
    let attempt = StartAttempt {
        not_after_unix_ms: Some(10_000),
        ..StartAttempt::default()
    };
    assert!(check_start(&attempt, 9_999).is_ok());
    assert!(check_start(&attempt, 10_000).is_ok());
    let refusal = check_start(&attempt, 10_001).unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::RequestDeadlineExceeded);
    assert!(refusal.detail().contains("1 ms"), "{refusal}");
}

#[test]
fn a_cancelled_fork_child_is_refused() {
    let attempt = StartAttempt {
        fork_child_cancelled: true,
        ..StartAttempt::default()
    };
    assert_eq!(
        check_start(&attempt, 0).unwrap_err().code(),
        RefusalCode::CreateCancelled
    );
}

#[test]
fn an_archived_restore_is_refused_when_fenced_or_past_its_lease() {
    let fenced = StartAttempt {
        archived_restore: Some(ArchivedRestore {
            fenced_or_discarded: true,
            lease_expires_unix_ms: u64::MAX,
        }),
        ..StartAttempt::default()
    };
    assert_eq!(
        check_start(&fenced, 0).unwrap_err().code(),
        RefusalCode::StaleGeneration
    );
    let leased = StartAttempt {
        archived_restore: Some(ArchivedRestore {
            fenced_or_discarded: false,
            lease_expires_unix_ms: 5_000,
        }),
        ..StartAttempt::default()
    };
    assert!(check_start(&leased, 5_000).is_ok());
    assert_eq!(
        check_start(&leased, 5_001).unwrap_err().code(),
        RefusalCode::RequestDeadlineExceeded
    );
}

#[test]
fn a_cancel_is_named_before_a_passed_deadline() {
    let attempt = StartAttempt {
        cancelled: true,
        not_after_unix_ms: Some(0),
        ..StartAttempt::default()
    };
    assert_eq!(
        check_start(&attempt, 1).unwrap_err().code(),
        RefusalCode::CreateCancelled
    );
}
