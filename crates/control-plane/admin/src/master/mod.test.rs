use std::sync::Arc;

use super::*;
use crate::testkit::{Rig, identity, node_record, speaking};

#[tokio::test]
async fn a_round_needs_the_tenure() {
    let rig = Rig::new();
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    assert!(matches!(
        round.round().await,
        Err(AdminError::NotHolder { .. })
    ));
    assert!(rig.nodes.state.lock().pushes.is_empty());
}

#[tokio::test]
async fn a_round_adopts_the_admitted_nodes_and_runs_its_steps() {
    let rig = Rig::new();
    rig.hold().await;
    let registry = vec![node_record("n1", 1, true), node_record("n2", 2, false)];
    rig.store.state.lock().registry = registry.clone();
    let registry = Registry::from_records(registry);
    rig.facts.state.lock().views = speaking(&rig, &registry).views;
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    assert_eq!(rig.facts.state.lock().watched, vec![identity("n1", 1)]);
    assert_eq!(
        rig.nodes.state.lock().pushes.len(),
        1,
        "the targets step ran"
    );
    assert_eq!(rig.store.state.lock().prunes, 1, "the tombstone step ran");
}

/// What a round remembers is of its fence: the one it had goes on where it was, a new one begins
/// with nothing.
#[tokio::test]
async fn a_tenure_under_another_fence_tells_the_nodes_again() {
    let rig = Rig::new();
    let first = rig.hold().await;
    let registry = vec![node_record("n1", 1, true)];
    let speak = || {
        let registry = Registry::from_records(registry.clone());
        rig.facts.state.lock().views = speaking(&rig, &registry).views;
    };
    rig.store.state.lock().registry = registry.clone();
    speak();
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    // The replica drops its tenure and claims it again within the lease: the fence stands, and
    // the node holds what it was told under it.
    rig.ctx.tenure.drop_held();
    assert_eq!(rig.hold().await.fence, first.fence);
    round.round().await.unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 1);

    rig.clock.advance(16_000);
    rig.take_over();
    rig.clock.advance(16_000);
    assert!(rig.hold().await.fence > first.fence);
    speak();
    round.round().await.unwrap();
    assert_eq!(
        rig.nodes.state.lock().pushes.len(),
        2,
        "the node is told again"
    );
}

/// A step that has no end takes its own time and nobody else's: the ones behind it run in the
/// same round.
#[tokio::test(start_paused = true)]
async fn a_step_whose_time_runs_out_leaves_the_others_theirs() {
    let rig = Rig::live(crate::config::Settings::default());
    rig.hold().await;
    let registry = vec![node_record("n1", 1, true)];
    rig.store.state.lock().registry = registry.clone();
    let registry = Registry::from_records(registry);
    rig.facts.state.lock().views = speaking(&rig, &registry).views;
    let hangs = ("n1".to_owned(), Duration::from_secs(3_600));
    rig.nodes.state.lock().answers_take = [hangs].into();
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    let start = tokio::time::Instant::now();
    round.round().await.unwrap();
    assert_eq!(start.elapsed(), budget::TARGETS);
    let metrics = rig.ctx.metrics;
    assert_eq!(metrics.steps_cut_total.get(Step::Targets), 1);
    assert_eq!(
        metrics
            .step_last_success_timestamp_seconds
            .get(Step::Targets),
        0
    );
    assert!(
        metrics
            .step_last_success_timestamp_seconds
            .get(Step::Notices)
            > 0
    );
    assert_eq!(rig.store.state.lock().prunes, 1);
}

/// The tenure went while the round read the registry: it opens no stream any more.
#[tokio::test]
async fn a_round_without_its_tenure_opens_no_stream() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.ctx.tenure.drop_held();
    assert_eq!(rig.ctx.tenure.if_held(held.fence, || ()), None);
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    assert!(round.round().await.is_err());
    assert_eq!(rig.facts.state.lock().watched, vec![]);
}

#[tokio::test]
async fn a_step_that_fails_does_not_stop_the_next() {
    let rig = Rig::new();
    rig.hold().await;
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    rig.store.state.lock().unavailable.insert("node_changes");
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    assert!(round.round().await.is_err(), "no registry, no round");
    rig.store.state.lock().unavailable.clear();
    round.round().await.unwrap();
}

/// Two nodes joined, and one of them has no line in the token file yet.
#[tokio::test]
async fn a_node_that_no_token_is_held_for_is_counted_until_it_has_one() {
    let rig = Rig::new();
    rig.hold().await;
    rig.store.state.lock().registry = vec![node_record("n1", 1, true), node_record("n2", 2, true)];
    rig.nodes.state.lock().without_token = ["n2".to_owned()].into();
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    assert_eq!(rig.ctx.metrics.nodes_without_token.value(), 1);
    rig.nodes.state.lock().without_token.clear();
    round.round().await.unwrap();
    assert_eq!(rig.ctx.metrics.nodes_without_token.value(), 0);
}

#[tokio::test]
async fn the_nodes_open_to_meltdown_are_counted_as_their_kernels_say() {
    let rig = Rig::new();
    rig.hold().await;
    let says = |node_id: &str, instance, line: Option<&str>| {
        let mut node = node_record(node_id, instance, true);
        node.cpu.meltdown = line.map(str::to_owned);
        node
    };
    rig.store.state.lock().registry = vec![
        says("n1", 1, Some("Vulnerable")),
        says("n2", 2, Some("Mitigation: PTI")),
        says("n3", 3, Some("Vulnerable; PTI disabled")),
        says("n4", 4, None),
    ];
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    assert_eq!(rig.ctx.metrics.nodes_open_to_meltdown.value(), 2);
}
