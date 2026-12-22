use std::sync::Arc;

use super::*;
use crate::testkit::{Rig, identity, node_record};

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
    rig.store.state.lock().registry = vec![node_record("n1", 1, true), node_record("n2", 2, false)];
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    assert_eq!(rig.facts.state.lock().watched, vec![identity("n1", 1)]);
    assert_eq!(
        rig.nodes.state.lock().pushes.len(),
        1,
        "the targets step ran"
    );
    assert_eq!(rig.store.state.lock().prunes, 1, "the tombstone step ran");
    round.release().await;
    assert_eq!(rig.facts.state.lock().released, 1);
}

#[tokio::test]
async fn a_tenure_claimed_again_under_its_fence_pushes_a_higher_revision() {
    let rig = Rig::new();
    let first = rig.hold().await;
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    round.round().await.unwrap();
    // The replica drops its tenure and claims it again within the lease: the fence stands.
    round.release().await;
    let again = rig.hold().await;
    assert_eq!(again.fence, first.fence);
    round.round().await.unwrap();
    let pushes = rig.nodes.state.lock().pushes.clone();
    assert_eq!(pushes.len(), 2, "the node is told again");
    assert_eq!(pushes[1].1.fence, pushes[0].1.fence);
    assert!(
        pushes[1].1.revision > pushes[0].1.revision,
        "a node takes a fence it knows only at a higher revision"
    );
}

#[tokio::test]
async fn a_step_that_fails_does_not_stop_the_next() {
    let rig = Rig::new();
    rig.hold().await;
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    rig.store.state.lock().unavailable.insert("node_snapshot");
    let round = MasterRound::new(Arc::clone(&rig.ctx), Arc::new(Policies::default()));
    assert!(round.round().await.is_err(), "no registry, no round");
    rig.store.state.lock().unavailable.clear();
    round.round().await.unwrap();
}
