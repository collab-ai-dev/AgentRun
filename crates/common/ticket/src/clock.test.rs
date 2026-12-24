use std::time::Duration;

use super::*;

#[test]
fn a_clock_before_1970_is_after_every_ticket() {
    assert_eq!(secs(UNIX_EPOCH - Duration::from_secs(1)), i64::MAX);
    assert_eq!(secs(UNIX_EPOCH + Duration::from_secs(7)), 7);
    assert!(now_secs() > 1_700_000_000);
}
