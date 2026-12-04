use std::time::Duration;

use super::*;
use crate::workload::{SimConfig, Workload};

fn sim() -> Simulation {
    let config = SimConfig {
        load: Duration::from_secs(1),
        settle: Duration::from_secs(1),
        nodes: 2,
        ..SimConfig::of(Workload::Scheduling, 1)
    };
    Simulation::new(config).unwrap()
}

#[test]
fn a_node_is_up_within_a_window_unless_its_history_says_otherwise() {
    let mut s = sim();
    let t0 = s.start.0;
    // A node whose life never changed ran the whole run.
    assert!(s.up_within(1, t0, t0 + 50_000));
    s.checks.history.insert(
        0,
        vec![
            (UnixMs(t0 + 10_000), Life::Silent),
            (UnixMs(t0 + 30_000), Life::Up),
        ],
    );
    assert!(s.up_within(0, t0, t0 + 5_000));
    assert!(!s.up_within(0, t0 + 11_000, t0 + 29_000));
    assert!(s.up_within(0, t0 + 11_000, t0 + 31_000));
    assert!(s.up_within(0, t0 + 9_000, t0 + 12_000));
}

#[test]
fn a_violation_is_kept_and_counted() {
    let mut s = sim();
    s.violate(ViolationKind::Quota, "over".to_owned());
    assert_eq!(s.violation_count, 1);
    assert_eq!(s.violations[0].kind, ViolationKind::Quota);
    for _ in 0..(crate::sim::MAX_VIOLATIONS_KEPT + 5) {
        s.violate(ViolationKind::Orphan, "x".to_owned());
    }
    assert_eq!(s.violations.len(), crate::sim::MAX_VIOLATIONS_KEPT);
    assert_eq!(
        s.violation_count,
        crate::sim::MAX_VIOLATIONS_KEPT as u64 + 6
    );
}

#[test]
fn kinds_have_names_of_their_own() {
    let kinds = [
        ViolationKind::PlacedTwice,
        ViolationKind::Quota,
        ViolationKind::Fairness,
        ViolationKind::Unresolved,
        ViolationKind::Orphan,
        ViolationKind::Tenure,
        ViolationKind::Tombstone,
        ViolationKind::Engine,
    ];
    let names: BTreeSet<&str> = kinds.iter().map(|k| k.name()).collect();
    assert_eq!(names.len(), kinds.len());
}

#[test]
fn a_fresh_run_breaks_nothing() {
    let mut s = sim();
    s.check_step();
    s.check_end();
    assert_eq!(s.violation_count, 0);
}
