#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::run;

#[test]
fn every_seed_keeps_one_decision_one_owner_and_positive_evidence() {
    let mut total = super::MobilityReport::default();
    for seed in 0..48 {
        let report = run(seed, 12).unwrap();
        assert!(
            report.violations.is_empty(),
            "seed {seed}: {:?}",
            report.violations
        );
        total.committed += report.committed;
        total.abandoned += report.abandoned;
        total.reverted += report.reverted;
        total.confirmed += report.confirmed;
        total.exhausted += report.exhausted;
        total.replicas += report.replicas;
        total.stale += report.stale;
        total.silent_refusals += report.silent_refusals;
        total.recoveries += report.recoveries;
    }
    // Every branch of the workload ran.
    for (what, count) in [
        ("committed", total.committed),
        ("abandoned", total.abandoned),
        ("reverted", total.reverted),
        ("confirmed", total.confirmed),
        ("replicas", total.replicas),
        ("stale", total.stale),
        ("silent refusals", total.silent_refusals),
        ("recoveries", total.recoveries),
    ] {
        assert!(count > 0, "no {what} in 48 seeds: {total:?}");
    }
}

#[test]
fn a_seed_is_one_run() {
    assert_eq!(run(7, 8).unwrap(), run(7, 8).unwrap());
}
