#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{CELL_SCENARIOS, Servers, run};

/// The branches each scenario must have run over its seeds.
fn branches(scenario: &str) -> &'static [&'static str] {
    match scenario {
        "archived-resume" => &[
            "archived",
            "raced resume refused",
            "resume replayed",
            "reverted",
            "confirmed",
        ],
        "fork-across-nodes" => &[
            "forks",
            "milestone replayed",
            "takeovers",
            "stale milestones refused",
            "completed",
        ],
        "snapshot-rollback" => &[
            "rollbacks refused before ready",
            "rollbacks",
            "held snapshot kept",
            "deleted",
        ],
        "template-distribution" => &[
            "registered",
            "registration replayed",
            "distributions",
            "versions deleted",
        ],
        "warm-frozen" => &[
            "profiles set",
            "profiles refused",
            "frozen keys",
            "running takes",
            "frozen takes",
        ],
        "copies-present" => &["binds", "concurrent binds", "stray reuses refused"],
        "create-miss-sync" => &[
            "published",
            "retired",
            "revoked",
            "misses answered",
            "revoked misses refused",
            "converged",
        ],
        "policy-update" => &[
            "published",
            "republications",
            "updates applied",
            "updates refused",
        ],
        "template-publication" => &["published", "registrations replayed", "completed"],
        _ => &[],
    }
}

#[test]
fn every_scenario_keeps_its_invariants_over_many_seeds_and_runs_every_branch() {
    for scenario in CELL_SCENARIOS {
        let mut totals = std::collections::BTreeMap::<String, u64>::new();
        for seed in 0..24 {
            let report = run(scenario, seed, 12, &Servers::default()).unwrap();
            assert!(
                report.violations.is_empty(),
                "{scenario} seed {seed}: {:?}",
                report.violations
            );
            for (branch, n) in report.counts {
                *totals.entry(branch).or_insert(0) += n;
            }
        }
        for branch in branches(scenario) {
            assert!(
                totals.get(*branch).copied().unwrap_or(0) > 0,
                "{scenario}: no {branch} in 24 seeds: {totals:?}"
            );
        }
    }
}

#[test]
fn a_seed_is_one_run() {
    for scenario in CELL_SCENARIOS {
        assert_eq!(
            run(scenario, 7, 6, &Servers::default()).unwrap(),
            run(scenario, 7, 6, &Servers::default()).unwrap()
        );
    }
}

#[test]
fn an_unknown_scenario_is_refused() {
    assert!(run("no-such-scenario", 1, 1, &Servers::default()).is_err());
}
