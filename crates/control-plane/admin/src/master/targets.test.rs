use agentrun_internal_api::models::{
    PushedToolkit, RegisteredTemplateRef, ToolsImage, ToolsRelease,
};

use super::*;
use crate::testkit::{Rig, node_record};

fn release(name: &str, state: ToolsReleaseState) -> ToolsRelease {
    ToolsRelease {
        name: name.to_owned(),
        state,
        images: vec![ToolsImage::default()],
        ..ToolsRelease::default()
    }
}

#[test]
fn retired_releases_are_not_pushed() {
    let releases = ToolsReleases {
        releases: vec![
            release("a", ToolsReleaseState::Staged),
            release("b", ToolsReleaseState::Active),
            release("c", ToolsReleaseState::Retired),
        ],
    };
    assert_eq!(tools_of(&releases).0.len(), 2);
}

#[test]
fn the_revision_rises_only_when_the_set_changes() {
    let mut m = TargetsMemory::default();
    assert!(m.adopt(TargetSet::default()));
    assert_eq!(m.revision(), 1);
    assert!(!m.adopt(TargetSet::default()));
    assert_eq!(m.revision(), 1);
    let mut next = TargetSet::default();
    next.toolkits.push(PushedToolkit::default());
    assert!(m.adopt(next));
    assert_eq!(m.revision(), 2);
}

#[test]
fn a_tenure_that_ends_keeps_the_revision_and_forgets_the_rest() {
    let mut m = TargetsMemory::default();
    assert!(m.adopt(TargetSet::default()));
    let mut next = TargetSet::default();
    next.toolkits.push(PushedToolkit::default());
    assert!(m.adopt(next.clone()));
    assert_eq!(m.revision(), 2);
    // The same replica claims again under the fence it had: its next set is above every
    // revision a node accepted under that fence.
    let mut again = m.ended();
    assert_eq!(again.revision(), 2);
    assert!(again.adopt(next), "the set is pushed again, as a new one");
    assert_eq!(again.revision(), 3);
}

#[tokio::test]
async fn each_node_is_pushed_until_it_holds_the_current_set() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.store.state.lock().distributed = vec![RegisteredTemplateRef {
        artifact_id: "tpl".to_owned(),
        ..RegisteredTemplateRef::default()
    }];
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let mut registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, false),
    ]);
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    {
        let pushes = rig.nodes.state.lock().pushes.clone();
        assert_eq!(pushes.len(), 1, "only admitted nodes are pushed");
        assert_eq!(pushes[0].1.fence, held.fence);
        assert_eq!(pushes[0].1.revision, 1);
        assert_eq!(pushes[0].1.templates.len(), 1);
    }
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(
        rig.nodes.state.lock().pushes.len(),
        1,
        "an unchanged set is not pushed again"
    );

    // A node that joins is told in the round that sees it.
    registry = Registry::from_records(vec![node_record("n1", 1, true), node_record("n3", 3, true)]);
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 2);

    // A changed set goes to every node, at the next revision.
    rig.store.state.lock().toolkits = vec![PushedToolkit::default()];
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    let pushes = rig.nodes.state.lock().pushes.clone();
    assert_eq!(pushes.len(), 4);
    assert!(pushes[2..].iter().all(|(_, p)| p.revision == 2));
}

#[tokio::test]
async fn a_failed_push_is_tried_again_next_round() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().push_fails.insert("n1".to_owned());
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    rig.nodes.state.lock().push_fails.clear();
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 1);
}

#[tokio::test]
async fn the_set_is_read_again_on_a_new_generation_or_after_thirty_seconds() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let registry = Registry::default();
    rig.store.state.lock().policy.revision = 1;
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 1);
    rig.store.state.lock().policy.template_generation = 9;
    rig.store.state.lock().policy.revision = 2;
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 2);
    rig.clock.advance(30_000);
    let held = rig.hold().await;
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 3);
}
