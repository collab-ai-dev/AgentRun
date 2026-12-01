use std::time::Duration;

use tokio::time::Instant;

use super::{MAX_DEADLINE_AHEAD, deadline_at};

#[test]
fn a_deadline_past_or_now_is_none() {
    assert!(deadline_at(1_000, 1_000).is_none());
    assert!(deadline_at(999, 1_000).is_none());
    assert!(deadline_at(0, 1_000).is_none());
}

#[test]
fn a_deadline_ahead_is_kept() {
    let before = Instant::now();
    let at = deadline_at(6_000, 1_000).unwrap();
    let left = at.saturating_duration_since(before);
    assert!(left <= Duration::from_secs(5) + Duration::from_millis(50));
    assert!(left >= Duration::from_millis(4_900));
}

#[test]
fn a_deadline_far_ahead_is_clamped_to_a_day() {
    let at = deadline_at(u64::MAX, 1_000).unwrap();
    assert!(at.saturating_duration_since(Instant::now()) <= MAX_DEADLINE_AHEAD);
}
