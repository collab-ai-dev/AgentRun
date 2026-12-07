#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;

use super::*;

const MIB: u64 = 1 << 20;

fn rule(hold_ms: u64) -> HoldRule {
    HoldRule {
        band: 2 * MIB,
        hold: Duration::from_millis(hold_ms),
        poll: Duration::from_millis(1),
    }
}

#[test]
fn a_reading_holds_once_it_stayed_in_its_band_for_the_hold() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut watch = HoldWatch::new(HoldRule::SHED);
    assert!(!watch.observe(900 * MIB, at(0)));
    // Free page reporting gives blocks back: each fall out of the band starts a window again.
    assert!(!watch.observe(700 * MIB, at(2_000)));
    assert!(!watch.observe(701 * MIB, at(4_000)));
    assert!(!watch.observe(699 * MIB, at(6_999)));
    assert!(watch.observe(702 * MIB, at(7_000)), "within 2 MiB for 5 s");
}

#[test]
fn a_reading_past_the_band_of_its_window_starts_another() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut watch = HoldWatch::new(HoldRule::SHED);
    assert!(!watch.observe(500 * MIB, at(0)));
    // A slow drift moves away from the window's first reading, not from the last one.
    assert!(!watch.observe(501 * MIB, at(1_000)));
    assert!(!watch.observe(503 * MIB, at(2_000)));
    assert!(!watch.observe(503 * MIB, at(6_999)));
    assert!(watch.observe(503 * MIB, at(7_000)));
}

#[test]
fn the_wait_ends_with_the_reading_that_held() {
    let mut readings: VecDeque<u64> = [900, 600, 400, 400].iter().map(|m| m * MIB).collect();
    let held = wait_until_held(
        || Ok(readings.pop_front().unwrap_or(400 * MIB)),
        rule(10),
        Instant::now() + Duration::from_secs(5),
    )
    .unwrap();
    assert_eq!(held, 400 * MIB);
}

#[test]
fn a_wait_past_its_deadline_answers_not_applied() {
    let mut next = 0u64;
    let started = Instant::now();
    let error = wait_until_held(
        || {
            next += 64 * MIB;
            Ok(next)
        },
        rule(10),
        Instant::now() + Duration::from_millis(20),
    )
    .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(20));
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.to_string().contains("did not hold"), "{error}");
}

#[test]
fn a_reading_that_fails_ends_the_wait_not_applied() {
    let error = wait_until_held(
        || Err(io::Error::other("memory.stat is gone")),
        rule(10),
        Instant::now() + Duration::from_secs(5),
    )
    .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}
