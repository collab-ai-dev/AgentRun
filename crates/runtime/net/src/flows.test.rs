use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::*;
use crate::conntrack::CtZones;

fn entry(zone: u16, tcp_state: Option<u8>, mark: u32) -> CtEntry {
    CtEntry {
        family: agentrun_network_policy::Family::V4,
        source: "169.254.0.21".parse().unwrap(),
        zones: CtZones {
            original: zone,
            ..CtZones::default()
        },
        mark,
        tcp_state,
        id: None,
        tuple: vec![0],
    }
}

#[test]
fn a_table_is_tight_at_three_quarters_and_never_without_a_maximum() {
    let fill = |entries, maximum| TableFill { entries, maximum };
    assert!(!fill(749, 1_000).is_tight());
    assert!(fill(750, 1_000).is_tight());
    assert!(!fill(u64::MAX, 0).is_tight());
    assert_eq!(fill(750, 1_000).excess(), 250);
    assert_eq!(fill(400, 1_000).excess(), 0);
}

#[test]
fn only_entries_that_carry_no_connection_may_go() {
    assert_eq!(may_go(&entry(7, None, 1)), Some(7), "a datagram flow");
    for state in [1, 2, 6, 7, 8] {
        assert_eq!(may_go(&entry(7, Some(state), 1)), Some(7), "state {state}");
    }
    for state in 3..=5 {
        assert_eq!(may_go(&entry(7, Some(state), 1)), None, "state {state}");
    }
    assert_eq!(may_go(&entry(7, None, DIRECT_ROUTE | 1)), None);
    assert_eq!(may_go(&entry(0, None, 1)), None, "no guest's");
}

/// Numbers that look random and are the same in every run.
fn numbers(mut state: u64) -> impl Iterator<Item = u64> {
    std::iter::repeat_with(move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    })
}

#[test]
fn a_trim_takes_what_it_was_asked_for_from_those_that_hold_the_most() {
    let mut numbers = numbers(1);
    let mut next = |below: u64| numbers.next().unwrap() % below;
    for _ in 0..2_000 {
        let guests = 1 + next(60) as u16;
        let most = 1 + next(20_000);
        let held: HashMap<u16, u64> = (1..=guests).map(|zone| (zone, next(most))).collect();
        let total: u64 = held.values().sum();
        let excess = next(total + 2_000);
        let (surplus, level) = surplus_of(&held, excess);
        let above: u64 = held.values().map(|n| n.saturating_sub(TRIM_KEEPS)).sum();
        let taken: u64 = surplus.values().sum();
        assert!(taken >= excess.min(above), "{held:?} {excess}");
        assert!(taken <= excess + u64::from(guests));
        assert!(level >= TRIM_KEEPS || excess == 0);
        for (zone, count) in &held {
            let left = count - surplus.get(zone).copied().unwrap_or(0);
            assert_eq!(
                left,
                if excess == 0 {
                    *count
                } else {
                    (*count).min(level)
                }
            );
        }
    }
    assert!(surplus_of(&HashMap::new(), 10).0.is_empty());
}

#[test]
fn trims_that_find_nothing_come_ever_later_and_one_that_does_ends_the_wait() {
    let tight = TableFill {
        entries: 900,
        maximum: 1_000,
    };
    let loose = TableFill {
        entries: 100,
        maximum: 1_000,
    };
    let mut pace = TrimPace::default();
    let mut now = Instant::now();
    assert!(pace.is_due(&tight, now) && !pace.is_due(&loose, now));
    for wait in [20, 40, 80, 160, 300, 300] {
        pace.ended(0, now);
        now += Duration::from_secs(wait);
        assert!(!pace.is_due(&tight, now - Duration::from_millis(1)));
        assert!(pace.is_due(&tight, now), "{wait}");
    }
    pace.ended(5, now);
    assert!(pace.is_due(&tight, now));
    pace.ended(0, now);
    assert!(pace.is_due(&tight, now + TRIM_WAIT));
}
