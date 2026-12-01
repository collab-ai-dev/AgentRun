use agentrun_internal_api::models::{ActiveAnchor, AnchorReplica};

use super::*;
use crate::testkit::{Rig, node_record};

fn replicated(id: &str, owner: u128) -> SandboxAnchor {
    SandboxAnchor::ActiveAnchor(ActiveAnchor {
        sandbox_id: id.to_owned(),
        owner: node_record("n1", owner, true).instance,
        replica: Some(AnchorReplica::default()),
        ..ActiveAnchor::default()
    })
}

#[tokio::test]
async fn only_a_withdrawn_owner_s_replicas_are_restored() {
    let rig = Rig::new();
    let held = rig.hold().await;
    {
        let mut s = rig.store.state.lock();
        s.replicated.insert(
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
            vec![replicated("a", 1), replicated("b", 1)],
        );
        s.replicated.insert(
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2)),
            vec![replicated("c", 2)],
        );
    }
    let registry = Registry::from_records(vec![
        node_record("n1", 1, false),
        node_record("n1", 2, true),
    ]);
    assert_eq!(run(&rig.ctx, &rig.api, &registry, held).await.unwrap(), 2);
    assert_eq!(
        rig.api.state.lock().recovered,
        vec!["a".to_owned(), "b".to_owned()]
    );
}

#[tokio::test]
async fn a_round_restores_at_most_sixty_four() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let many: Vec<SandboxAnchor> = (0..100)
        .map(|i| replicated(&format!("s{i:03}"), 1))
        .collect();
    rig.store.state.lock().replicated.insert(
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        many,
    );
    let registry = Registry::from_records(vec![node_record("n1", 1, false)]);
    assert_eq!(
        run(&rig.ctx, &rig.api, &registry, held).await.unwrap(),
        PER_ROUND
    );
}
