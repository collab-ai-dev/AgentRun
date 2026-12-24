//! What the collector's metrics say of a condemnation that waits. The families are the process's,
//! so this is a target of its own, with one test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_collector::{METRICS, Mode, RoundOutcome, RoundReport};
use support::*;

#[tokio::test]
async fn a_condemnation_that_waits_for_a_node_has_an_age_until_it_is_purged() {
    let cell = Cell::new();
    let silent = cell.add_node("node-a");
    cell.add_node("node-b");
    cell.upload(name(1), DAY * 2).await;
    cell.nodes.set_answering(&silent, Answering::Silent);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let waits = |report: &RoundReport| {
        assert!(matches!(report.outcome, RoundOutcome::AwaitingNodes { .. }));
        assert_eq!(METRICS.unanswered_nodes.value(), 1);
        METRICS.condemnation_age_seconds.value()
    };
    assert_eq!(waits(&cell.round(&collector).await), 0);
    assert_eq!(METRICS.unreached_bytes.value(), 5);
    cell.clock.advance(DAY);
    let age = waits(&cell.round(&collector).await);
    assert!((86_400..86_460).contains(&age), "{age}");
    assert_eq!(METRICS.last_purge_timestamp_seconds.value(), 0);

    cell.nodes.set_answering(&silent, Answering::Yes);
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(METRICS.unanswered_nodes.value(), 0);
    assert_eq!(METRICS.condemnation_age_seconds.value(), 0);
    let purged = METRICS.last_purge_timestamp_seconds.value();
    assert!((cell.clock.now_ms() / 1000 - purged).abs() < 60, "{purged}");
}
