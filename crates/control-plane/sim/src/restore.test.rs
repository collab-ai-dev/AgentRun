#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{Planted, RestoreReport, Servers, run, run_with};

#[test]
fn a_lost_confirm_never_leaves_two_owners() {
    let mut total = RestoreReport::default();
    for seed in 0..64 {
        let report = run(seed, 4, &Servers::default()).unwrap();
        assert!(report.passed(), "{report}");
        total.confirms_lost += report.confirms_lost;
        total.refused += report.refused;
        total.failed += report.failed;
        total.settled += report.settled;
        total.fences += report.fences;
        total.found_busy += report.found_busy;
        total.reverted += report.reverted;
        total.passed_over += report.passed_over;
        total.archived += report.archived;
        total.discarded += report.discarded;
    }
    // Every branch of the workload ran.
    for (what, count) in [
        ("lost confirms", total.confirms_lost),
        ("refused restores", total.refused),
        ("failed restores", total.failed),
        ("settled restores", total.settled),
        ("fences", total.fences),
        ("busy runs", total.found_busy),
        ("reverts", total.reverted),
        ("lost targets", total.passed_over),
        ("archives", total.archived),
        ("discarded runs", total.discarded),
    ] {
        assert!(count > 0, "no {what} in 64 seeds: {total}");
    }
}

/// Each defect that a node could have is found, so a search that finds nothing says something.
#[test]
fn a_node_that_forgets_is_found() {
    for (planted, broken) in [
        (
            Planted::ForgetsBusyRuns,
            "turned back while its target holds the run",
        ),
        (
            Planted::ForgetsStarts,
            "turned back while its target holds the run",
        ),
        (Planted::ForgetsRefusals, "after its anchor was turned back"),
    ] {
        let found = (0..256).find_map(|seed| {
            let report = run_with(seed, 4, &Servers::default(), planted).unwrap();
            report.violations.first().map(|what| (seed, what.clone()))
        });
        let (seed, what) = found.unwrap_or_else(|| panic!("{planted:?} was not found"));
        assert!(what.contains(broken), "{planted:?}, seed {seed}: {what}");
    }
}

#[test]
fn a_seed_is_one_run() {
    assert_eq!(
        run(7, 4, &Servers::default()).unwrap(),
        run(7, 4, &Servers::default()).unwrap()
    );
}
