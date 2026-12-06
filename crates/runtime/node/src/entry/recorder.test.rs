use std::time::Duration;

use super::{BOUND, Settling};

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn a_record_that_stops_growing_settles_once_a_window_passed() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 1_000));
    assert!(!settling.sample(ms(250), 6_000));
    // 5,000 pages more than at the restore, a window ago.
    assert!(!settling.sample(ms(2_000), 6_000));
    // Unchanged since 250 ms, but that is not yet a window ago.
    assert!(!settling.sample(ms(2_200), 6_000));
    // Grew by 50 since 250 ms, a window ago: at most 1/64 of 6,050.
    assert!(settling.sample(ms(2_250), 6_050));
}

#[test]
fn growth_above_a_sixty_fourth_over_the_window_is_not_settled() {
    let mut settling = Settling::default();
    let mut pages = 6_400;
    for step in 0..40u64 {
        // 200 pages every 250 ms: 1,600 over a window, above 1/64 of the record.
        assert!(!settling.sample(ms(step * 250), pages), "at {step}");
        pages += 200;
    }
}

#[test]
fn a_record_settles_at_the_bound_whatever_it_does() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 0));
    assert!(!settling.sample(BOUND - ms(1), 1 << 20));
    assert!(settling.sample(BOUND, 2 << 20));
}

#[test]
fn an_empty_record_settles_after_a_window() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 0));
    assert!(!settling.sample(ms(1_000), 0));
    assert!(settling.sample(ms(2_000), 0));
}
