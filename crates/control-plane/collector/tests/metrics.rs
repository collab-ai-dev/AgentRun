//! What the collector's metrics say of its rounds, and of a condemnation that waits. The families
//! are the process's, so this is a target of its own, with one test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_collector::{METRICS, Mode, RoundLabel, RoundOutcome, RoundReport};
use support::*;

/// The counters of `outcome`'s rounds, of the candidates, of the doomed, of the deleted and of the
/// tenures lost.
fn counted(outcome: RoundLabel) -> [u64; 5] {
    [
        METRICS.rounds_total.get(outcome),
        METRICS.candidates_total.value(),
        METRICS.doomed_total.value(),
        METRICS.deleted_total.value(),
        METRICS.tenure_lost_total.value(),
    ]
}

#[tokio::test]
async fn the_metrics_tell_what_each_round_did() {
    a_condemnation_that_waits_for_a_node_has_an_age_until_it_is_purged().await;
    each_round_is_counted_once_by_how_it_ended().await;
}

/// Four rounds with a known end: nothing to do, two copies deleted, nothing again, and another
/// collector holds the tenure.
async fn each_round_is_counted_once_by_how_it_ended() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let before = counted(RoundLabel::Idle);
    assert_eq!(cell.round(&collector).await.outcome, RoundOutcome::Idle);
    let [rounds, others @ ..] = before;
    let idle = counted(RoundLabel::Idle);
    assert_eq!(idle[0], rounds + 1);
    assert_eq!(
        idle[1..],
        others,
        "a round with nothing to do counts nothing"
    );
    assert_eq!(METRICS.tenure_held.value(), 1);

    for n in 1..=2 {
        cell.upload(name(n), DAY * 2).await;
    }
    let before = counted(RoundLabel::Purged);
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 2 });
    let [rounds, candidates, doomed, deleted, lost] = before;
    let purged = [rounds + 1, candidates + 2, doomed + 2, deleted + 2, lost];
    assert_eq!(counted(RoundLabel::Purged), purged);

    assert_eq!(cell.round(&collector).await.outcome, RoundOutcome::Idle);
    assert_eq!(counted(RoundLabel::Purged), purged, "they are counted once");
    assert_eq!(counted(RoundLabel::Idle)[0], idle[0] + 1);

    let before = counted(RoundLabel::NotHeld);
    let other = cell.collector("c2", settings(Mode::Enforce));
    let outcome = cell.round(&other).await.outcome;
    assert!(matches!(outcome, RoundOutcome::NotHeld { .. }));
    let [rounds, others @ ..] = before;
    let passed_over = counted(RoundLabel::NotHeld);
    assert_eq!(passed_over[0], rounds + 1);
    assert_eq!(passed_over[1..], others);
    assert_eq!(METRICS.tenure_held.value(), 0);
}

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
