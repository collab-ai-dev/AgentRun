use std::time::Duration;

use agentrun_scheduling::UnixMs;

use super::Trouble;
use crate::event::Fault;
use crate::node::NodeFailure;
use crate::report::Report;
use crate::sim::Simulation;
use crate::workload::{Faults, Scripted, SimConfig, TenantPlan, Workload};

/// A cell of `nodes` nodes and `replicas` replicas whose last node fails every create as `how`
/// from the second to the fourth second of its load.
fn run(nodes: usize, replicas: usize, how: NodeFailure) -> Report {
    let config = SimConfig {
        nodes,
        replicas,
        tenants: vec![TenantPlan::plain(); 2],
        rate_per_sec: 40,
        load: Duration::from_secs(15),
        settle: Duration::from_secs(45),
        dwell_max_ms: 2_000,
        faults: Faults::NONE,
        scripted: vec![Scripted {
            at: Duration::from_secs(2),
            fault: Fault::NodeFails(how),
            target: nodes - 1,
            length: Duration::from_secs(2),
        }],
        ..SimConfig::of(Workload::Scheduling, 11)
    };
    let report = Simulation::new(config).unwrap().run().unwrap();
    assert!(report.passed(), "{report}");
    assert!(
        report.stats.trouble.outcomes.values().sum::<u64>() > 40,
        "{report}"
    );
    report
}

/// Whether each create that arrived while the node failed was placed.
fn all_placed(trouble: &Trouble) -> bool {
    trouble.outcomes.keys().all(|outcome| outcome == "placed")
}

/// A quick and empty node that refuses everything looks like the best of its cell, and gets a few
/// creates of the hundreds that arrive: each of them is placed elsewhere.
#[test]
fn a_node_that_refuses_every_create_costs_a_cell_of_eight_a_few_attempts() {
    let report = run(8, 1, NodeFailure::Refuses);
    let trouble = &report.stats.trouble;
    assert!(all_placed(trouble), "{report}");
    assert!((1..=4).contains(&trouble.attempts), "{report}");
    assert!(trouble.recovered_after_ms.unwrap() <= 15_000, "{report}");
}

/// A replica learns by itself what a node is worth, so each pays for it once.
#[test]
fn each_replica_pays_for_a_failing_node_once() {
    let report = run(8, 2, NodeFailure::Refuses);
    let trouble = &report.stats.trouble;
    assert!(all_placed(trouble), "{report}");
    assert!(trouble.attempts <= 8, "{report}");
}

/// A start that fails after it was admitted is known to have failed: its create goes on elsewhere.
#[test]
fn a_node_whose_every_start_fails_fails_no_create() {
    let report = run(8, 1, NodeFailure::FailsAfterAdmission);
    let trouble = &report.stats.trouble;
    assert!(all_placed(trouble), "{report}");
    assert!((1..=8).contains(&trouble.attempts), "{report}");
}

/// A node that answers nothing may have started what it was sent. What it was asked meanwhile is
/// looked for, and nothing it did not hold is told as held.
#[test]
fn a_node_that_never_answers_loses_no_create_it_was_not_sent() {
    let report = run(8, 1, NodeFailure::NeverAnswers);
    let trouble = &report.stats.trouble;
    let lost: u64 = trouble
        .outcomes
        .iter()
        .filter(|(outcome, _)| *outcome != "placed")
        .map(|(_, n)| n)
        .sum();
    assert!(trouble.attempts >= 1, "{report}");
    assert!(lost <= trouble.attempts, "{report}");
}

/// The only node of a cell is not given up: its creates wait, and are placed once it serves.
#[test]
fn a_cell_of_one_failing_node_places_every_create_once_it_serves() {
    let report = run(1, 1, NodeFailure::Refuses);
    let trouble = &report.stats.trouble;
    assert!(all_placed(trouble), "{report}");
    assert!(trouble.recovered_after_ms.unwrap() <= 5_000, "{report}");
}

#[test]
fn a_window_counts_what_arrived_in_it_and_the_first_create_after_it() {
    let mut trouble = Trouble::default();
    let left = crate::client::ClientOutcome::Ambiguous {
        sandboxes: Vec::new(),
    };
    trouble.begin(3, UnixMs(100));
    trouble.answered(&left, UnixMs(99), UnixMs(150));
    assert!(trouble.outcomes.is_empty());
    trouble.answered(&left, UnixMs(100), UnixMs(150));
    trouble.end(3, UnixMs(200));
    trouble.answered(&left, UnixMs(199), UnixMs(260));
    trouble.answered(&left, UnixMs(200), UnixMs(900));
    assert_eq!(trouble.outcomes[&left.name()], 2);
    assert_eq!(trouble.answered_after_ms, 60);
    trouble.admitted(2, UnixMs(210));
    assert_eq!(trouble.recovered_after_ms, None);
    trouble.admitted(3, UnixMs(230));
    trouble.admitted(3, UnixMs(990));
    assert_eq!(trouble.recovered_after_ms, Some(30));
}
