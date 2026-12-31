use std::time::{Duration, Instant};

use super::*;

fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

#[test]
fn builds_climb_by_one_past_what_proved_fast_side_by_side() {
    let mut pace = Pace::default();
    let now = Instant::now();
    let first: Vec<_> = (0..3).map(|_| pace.begin()).collect();
    assert_eq!(pace.running(), 3);
    assert_eq!(pace.wait(now, false), None, "nothing was learnt yet");
    pace.built(first[0], ms(1), now);
    assert_eq!(pace.allowed(), 4, "three ran at once");
    pace.built(first[1], ms(1), now);
    assert_eq!(pace.allowed(), 4);
    pace.end(first[2]);
    assert_eq!(pace.allowed(), 4, "a failure teaches nothing");
    // One alone proves no more than that one may have another beside it.
    let alone = pace.begin();
    pace.built(alone, ms(1), now);
    assert_eq!(pace.allowed(), 2);
    let two = [pace.begin(), pace.begin()];
    assert_eq!(pace.wait(now, false), Some(BUILD_RECHECK));
    for ticket in two {
        pace.built(ticket, ms(1), now);
    }
    assert_eq!(pace.allowed(), 3);
}

#[test]
fn one_build_runs_beside_a_start() {
    let mut pace = Pace::default();
    let now = Instant::now();
    assert_eq!(pace.wait(now, true), None);
    pace.begin();
    assert_eq!(pace.wait(now, true), Some(BUILD_RECHECK));
    assert_eq!(pace.wait(now, false), None);
}

/// What halves is what ran beside the slow build, not what is left when it ends; and of two slow
/// ones the later end holds.
#[test]
fn a_slow_build_halves_what_ran_beside_it_and_holds_for_its_lateness() {
    let mut pace = Pace::default();
    let now = Instant::now();
    let builds: Vec<_> = (0..8).map(|_| pace.begin()).collect();
    for ticket in &builds[..6] {
        pace.built(*ticket, ms(2), now);
    }
    assert_eq!(pace.allowed(), 9);
    pace.built(builds[6], ms(120), now);
    assert_eq!(pace.allowed(), 4, "eight ran beside it");
    let late = pace.wait(now, false).unwrap();
    assert!(late > ms(110) && late < ms(120), "{late:?}");
    pace.built(builds[7], ms(30), now);
    assert_eq!(pace.wait(now, false), Some(late), "the longer hold stands");
    assert_eq!(pace.wait(now + late, false), None);
    // Many times the fast one but short, and long but usual, are not slow.
    let mut pace = Pace::default();
    for took in [1, 19, 1] {
        let ticket = pace.begin();
        pace.built(ticket, ms(took), now);
        assert_eq!(pace.wait(now, false), None);
    }
    let mut pace = Pace::default();
    for took in [60, 90, 200] {
        let ticket = pace.begin();
        pace.built(ticket, ms(took), now);
        assert_eq!(pace.wait(now, false), None);
    }
}

#[test]
fn a_build_reported_twice_or_never_begun_changes_nothing() {
    let mut pace = Pace::default();
    let now = Instant::now();
    let ticket = pace.begin();
    pace.built(ticket, ms(1), now);
    let allowed = pace.allowed();
    pace.built(ticket, ms(500), now);
    pace.end(ticket);
    assert_eq!((pace.running(), pace.allowed()), (0, allowed));
    assert_eq!(pace.wait(now, false), None);
}

#[test]
fn failures_wait_ever_longer_and_are_told_once_a_minute() {
    let mut backoff = Backoff::default();
    let start = Instant::now();
    let (mut now, mut at, mut told) = (start, Vec::new(), 0);
    assert!(backoff.wait(now).is_none());
    assert!(backoff.succeeded(now).is_none(), "nothing ended");
    while now < start + Duration::from_secs(600) {
        at.push((now - start).as_millis());
        told += usize::from(backoff.failed(now).is_some());
        now += backoff.wait(now).unwrap();
        assert!(backoff.wait(now).is_none());
    }
    assert_eq!(
        at[..9],
        [0, 100, 300, 700, 1_500, 3_100, 6_300, 11_300, 16_300]
    );
    assert!((10..=11).contains(&told), "{told}");
    let ended = backoff.succeeded(now).unwrap();
    assert_eq!(ended.failures as usize, at.len());
    assert!(ended.since >= Duration::from_secs(600));
    assert!(backoff.wait(now).is_none());
    assert_eq!(
        backoff.failed(now),
        Some(Told {
            failures: 1,
            since: Duration::ZERO
        })
    );
    assert_eq!(backoff.wait(now), Some(FIRST_BACKOFF));
}
