//! What the collector's metrics say of its rounds, and of a condemnation that waits. The families
//! are the process's, so this is a target of its own, with one test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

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
    each_result_has_its_own_count().await;
    a_tenure_that_passes_is_lost_once().await;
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

/// Four rounds: a node is silent, three of four candidates go, nothing is left, and the origin
/// cannot be read.
async fn each_result_has_its_own_count() {
    let cell = Cell::new();
    let node = cell.add_node("node-a");
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let labels = [
        RoundLabel::AwaitingNodes,
        RoundLabel::Purged,
        RoundLabel::Idle,
        RoundLabel::Failed,
    ];
    let rounds = || labels.map(|label| METRICS.rounds_total.get(label));
    let before = (rounds(), counted(RoundLabel::Purged));
    for n in 1..=4 {
        cell.upload(name(n), DAY * 2).await;
    }
    assert!(cell.nodes.claim(&node, &blob(4)));
    cell.nodes.set_answering(&node, Answering::Silent);
    cell.round(&collector).await;
    cell.nodes.set_answering(&node, Answering::Yes);
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 3 });
    let [_, candidates, doomed, deleted, _] = before.1;
    let now = counted(RoundLabel::Purged);
    assert_eq!(now[1..4], [candidates + 4, doomed + 3, deleted + 3]);

    cell.nodes.unclaim(&node, &blob(4));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(cell.round(&collector).await.outcome, RoundOutcome::Idle);
    // Where the origin was there is a file now, which cannot be listed.
    std::fs::remove_dir_all(cell.dir.path()).unwrap();
    std::fs::write(cell.dir.path(), b"").unwrap();
    assert!(collector.round().await.is_err());
    std::fs::remove_file(cell.dir.path()).unwrap();
    let [waited, purged, idle, failed] = before.0;
    assert_eq!(rounds(), [waited + 1, purged + 2, idle + 1, failed + 1]);
    assert_eq!(METRICS.mode.value(), 2, "enforce");
    assert_eq!(METRICS.tenure_held.value(), 1, "a failed round keeps it");
}

/// Not held, held twice, and not held twice.
async fn a_tenure_that_passes_is_lost_once() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let other = cell.collector("c2", settings(Mode::Enforce));
    let lost = METRICS.tenure_lost_total.value();
    let mut seen = Vec::new();
    for passes_to in [Some(&other), Some(&collector), None, Some(&other), None] {
        if let Some(next) = passes_to {
            cell.clock.advance(Duration::from_secs(61));
            cell.round(next).await;
        }
        cell.round(&collector).await;
        let losses = METRICS.tenure_lost_total.value() - lost;
        seen.push((METRICS.tenure_held.value(), losses));
    }
    assert_eq!(seen, [(0, 0), (1, 0), (1, 0), (0, 1), (0, 1)]);
}
