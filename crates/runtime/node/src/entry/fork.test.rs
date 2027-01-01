#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::Disposition;
use agentrun_node_store::NodeState;

use super::ForkRequest;
use crate::testing::{FakeFault, FakeNode, mutation};

fn request(node: &FakeNode, count: u32, mutation: crate::Mutation) -> ForkRequest {
    ForkRequest {
        mutation,
        count,
        hook_timeout_ms: None,
        child: node.boot_request(crate::testing::sandbox()),
    }
}

#[test]
fn a_fork_restores_each_child_from_one_checkpoint_in_slot_order() {
    let node = FakeNode::new();
    let parent = node.create();
    let fork = mutation();
    let forked = node.engine().fork(parent, request(&node, 3, fork)).unwrap();
    assert!(forked.failure.is_none());
    assert_eq!(forked.children.len(), 3);
    for child in &forked.children {
        assert_eq!(child.state(), NodeState::Running);
        assert_eq!(child.checkpoint(), None);
        assert_eq!(
            child.entry().record.start.checkpoint,
            Some(forked.artifact_id)
        );
    }
    assert_eq!(
        node.engine().get(parent).unwrap().state(),
        NodeState::Running,
        "the parent runs on"
    );
    // A retry with the same operation answers the same checkpoint and children.
    let again = node.engine().fork(parent, request(&node, 3, fork)).unwrap();
    assert_eq!(again.artifact_id, forked.artifact_id);
    let ids: Vec<_> = again
        .children
        .iter()
        .map(|child| child.sandbox_id())
        .collect();
    let first: Vec<_> = forked
        .children
        .iter()
        .map(|child| child.sandbox_id())
        .collect();
    assert_eq!(ids, first);
}

#[test]
fn a_fork_s_children_are_guarded_and_rest_as_their_parent_does() {
    let node = FakeNode::new();
    let ask = agentrun_domain::IdleReclaimAsk::checked(60, None, None).unwrap();
    let parent = crate::testing::sandbox();
    let options = crate::StartOptions {
        early_kill: Some(false),
        idle_reclaim: ask,
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(parent), options)
        .unwrap();
    let fork = request(&node, 2, mutation());
    let forked = node.engine().fork(parent, fork).unwrap();
    assert!(forked.failure.is_none());
    for child in &forked.children {
        let record = &child.entry().record;
        assert_eq!(record.early_kill, Some(false));
        assert_eq!(record.idle_reclaim, ask);
        let script = node.guest.script.lock();
        let said: Vec<Option<u32>> = script
            .settings
            .iter()
            .filter(|(id, _)| *id == child.sandbox_id())
            .map(|(_, settings)| settings.idle_reclaim.map(|idle| idle.after_secs))
            .collect();
        assert_eq!(said, [Some(60)]);
    }
}

#[test]
fn a_refused_child_ends_the_fork_and_a_retry_restores_the_rest() {
    let node = FakeNode::new();
    let parent = node.create();
    let fork = mutation();
    node.engine()
        .snapshot(
            parent,
            crate::SnapshotRequest {
                mutation: fork,
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    // The first child restores; the second is refused by its host.
    let first = node.engine().fork(parent, request(&node, 1, fork)).unwrap();
    assert_eq!(first.children.len(), 1);
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    let failed = node.engine().fork(parent, request(&node, 3, fork)).unwrap();
    assert_eq!(
        failed.children.len(),
        1,
        "the children already restored stay"
    );
    assert!(failed.failure.is_some());
    node.engine().run_chores();
    let retried = node.engine().fork(parent, request(&node, 3, fork)).unwrap();
    assert!(retried.failure.is_none(), "{:?}", retried.failure);
    assert_eq!(retried.children.len(), 3);
    assert_eq!(
        retried.children[0].sandbox_id(),
        first.children[0].sandbox_id()
    );
}

#[test]
fn a_fork_past_the_nodes_most_children_is_invalid() {
    let node = FakeNode::new();
    let parent = node.create();
    assert!(matches!(
        node.engine().fork(parent, request(&node, 17, mutation())),
        Err(crate::EngineError::InvalidRequest { .. })
    ));
    assert!(matches!(
        node.engine().fork(parent, request(&node, 0, mutation())),
        Err(crate::EngineError::InvalidRequest { .. })
    ));
}
