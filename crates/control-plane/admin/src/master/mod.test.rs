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
