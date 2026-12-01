use super::*;

#[test]
fn a_sentry_guest_writes_the_soft_limit_beside_the_hard_one() {
    assert_eq!(
        limits(1600, false),
        Limits {
            max: 1600,
            high: None
        }
    );
    assert_eq!(
        limits(1600, true),
        Limits {
            max: 1600,
            high: Some(1500)
        }
    );
}
