use std::sync::Arc;

use super::*;
use crate::testkit::{Rig, node_record};

#[tokio::test]
async fn a_claim_that_finds_another_holder_releases_what_was_held() {
    let rig = Rig::new();
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    assert_eq!(worker.claim().await, Claim::Acquired { fence: 1 });
    rig.clock.advance(16_000);
    rig.take_over();
    assert_eq!(worker.claim().await, Claim::Elsewhere);
    assert_eq!(rig.facts.state.lock().released, 1);
}

#[tokio::test]
async fn the_holder_loops_run_only_while_the_tenure_is_held() {
    let rig = Rig::new();
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    worker.master().await;
    assert!(rig.nodes.state.lock().pushes.is_empty());
    worker.claim().await;
    worker.master().await;
    assert_eq!(rig.nodes.state.lock().pushes.len(), 1);
}

#[tokio::test]
async fn run_stops_on_shutdown() {
    let rig = Rig::new();
    let worker = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    worker.run(async {}).await;
    assert!(!rig.ctx.tenure.holds());
}
