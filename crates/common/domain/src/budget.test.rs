use agentrun_error::{ErrorExt, InternalCode, OperationKind, PublicCode, StatusCode};

use super::*;
use crate::test_support::is_invalid;

#[test]
fn a_budget_is_at_least_one_millisecond() {
    assert_eq!(Budget::from_ms(1).unwrap().as_ms(), 1);
    assert!(is_invalid(Budget::from_ms(0)));
    assert_eq!(
        Budget::from_ms(1500).unwrap().as_duration(),
        Duration::from_millis(1500)
    );
}

#[test]
fn the_return_margin_applies_from_its_threshold() {
    let margin = ReturnMargin::DEFAULT;
    assert_eq!(margin.for_timeout(2_999), 0);
    assert_eq!(margin.for_timeout(3_000), 1_000);
    assert_eq!(margin.for_timeout(60_000), 1_000);
    assert!(ReturnMargin::new(2_999, 3_000).is_ok());
    assert!(is_invalid(ReturnMargin::new(3_000, 3_000)));
    assert!(is_invalid(ReturnMargin::new(3_001, 3_000)));
    assert_eq!(ReturnMargin::default(), ReturnMargin::DEFAULT);
}

#[test]
fn a_create_budget_is_the_timeout_less_the_spent_time_and_the_margin() {
    let margin = ReturnMargin::DEFAULT;
    assert_eq!(
        Budget::for_create(60_000, 250, margin).unwrap().as_ms(),
        58_750
    );
    // Below the threshold no margin is kept.
    assert_eq!(
        Budget::for_create(2_000, 500, margin).unwrap().as_ms(),
        1_500
    );
    // At the threshold the margin is kept.
    assert_eq!(Budget::for_create(3_000, 1_999, margin).unwrap().as_ms(), 1);
}

#[test]
fn no_time_left_is_capacity_unavailable_for_a_create() {
    let margin = ReturnMargin::DEFAULT;
    let error = Budget::for_create(3_000, 2_000, margin).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::BudgetExhausted)
    );
    assert_eq!(
        error
            .status_code()
            .public_answer(OperationKind::Create)
            .unwrap()
            .code,
        PublicCode::CapacityUnavailable
    );
    assert!(Budget::for_create(1_000, 1_000, margin).is_err());
    assert!(Budget::for_create(1_000, 5_000, margin).is_err());
    assert!(Budget::for_create(0, 0, margin).is_err());
}

#[test]
fn admission_at_the_bound_is_in_time() {
    let bound = NotAfter::from_unix_ms(10_000);
    assert!(!bound.is_late(9_999));
    assert!(!bound.is_late(10_000));
    assert!(bound.is_late(10_001));
    assert!(bound.check(10_000).is_ok());
    let error = bound.check(10_001).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::RequestDeadlineExceeded)
    );
    assert!(error.is_retryable());
}

#[test]
fn a_bound_comes_from_the_budget_and_gives_back_what_is_left() {
    let budget = Budget::from_ms(5_000).unwrap();
    let bound = budget.not_after(1_000);
    assert_eq!(bound.unix_ms(), 6_000);
    assert_eq!(bound.remaining(1_000).unwrap(), budget);
    assert_eq!(bound.remaining(5_999).unwrap().as_ms(), 1);
    assert!(bound.remaining(6_000).is_none());
    assert!(bound.remaining(7_000).is_none());
    assert_eq!(bound.with_allowance(1_000).unix_ms(), 7_000);
    assert_eq!(
        NotAfter::from_unix_ms(u64::MAX).with_allowance(1).unix_ms(),
        u64::MAX
    );
    assert_eq!(budget.not_after(u64::MAX).unix_ms(), u64::MAX);
}

#[test]
fn serde_goes_through_the_checks() {
    assert_eq!(serde_json::from_str::<Budget>("7").unwrap().as_ms(), 7);
    assert!(serde_json::from_str::<Budget>("0").is_err());
    assert_eq!(
        serde_json::to_string(&Budget::from_ms(9).unwrap()).unwrap(),
        "9"
    );
    assert_eq!(
        serde_json::from_str::<NotAfter>("0").unwrap(),
        NotAfter::from_unix_ms(0)
    );
    assert!(serde_json::from_str::<NotAfter>("-1").is_err());
    assert!(is_invalid(NotAfter::try_from(-1_i64)));
    assert_eq!(NotAfter::try_from(5_i64).unwrap().unix_ms(), 5);
}
