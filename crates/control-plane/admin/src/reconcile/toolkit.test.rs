use agentrun_internal_api::models::{
    ArtifactStageRequest, CoordinatorPlan, InternalErrorCode, NodeToolkitBuild,
    NodeToolkitBuildState, OperationKind, OperationStatus,
};

use super::*;
use crate::registry::Registry;
use crate::testkit::{Rig, T0, lease, node_record, operation, refused, unanswered};

fn build(state: NodeToolkitBuildState) -> NodeToolkitBuild {
    NodeToolkitBuild {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        state,
        digest: Some("sha256:aa".to_owned()),
        size_bytes: Some(10),
        origin: Some("origin://o/k".to_owned()),
        error: Some("boom".to_owned()),
    }
}

#[test]
fn a_ready_build_settles_ready() {
    let b = build(NodeToolkitBuildState::Ready);
    assert_eq!(
        judge(Some(Ok(&b)), T0, T0),
        Verdict::Ready {
            digest: "sha256:aa".to_owned(),
            size_bytes: 10,
            origin: "origin://o/k".to_owned()
        }
    );
}

#[test]
fn a_ready_build_without_its_image_fails() {
    let mut b = build(NodeToolkitBuildState::Ready);
    b.digest = None;
    assert!(matches!(judge(Some(Ok(&b)), T0, T0), Verdict::Failed(_)));
}

#[test]
fn a_building_or_unreachable_node_waits() {
    let b = build(NodeToolkitBuildState::Building);
    assert_eq!(judge(Some(Ok(&b)), T0, T0 + 600_000), Verdict::Wait);
    assert_eq!(
        judge(Some(Err(&unanswered())), T0, T0 + 600_000),
        Verdict::Wait
    );
}

#[test]
fn no_result_fails_only_past_thirty_seconds() {
    let missing = refused(InternalErrorCode::NotFound, 404);
    assert_eq!(judge(Some(Err(&missing)), T0, T0 + 30_000), Verdict::Wait);
    assert!(matches!(
        judge(Some(Err(&missing)), T0, T0 + 30_001),
        Verdict::Failed(_)
    ));
    assert!(matches!(judge(None, T0, T0 + 30_001), Verdict::Failed(_)));
}

fn toolkit_op(rig: &Rig) -> InternalOperationView {
    let mut view = operation(OperationKind::ToolkitBuild, 1);
    view.artifact_stage = Some(ArtifactStageRequest {
        artifact_id: "tk1".to_owned(),
        ..ArtifactStageRequest::default()
    });
    view.coordinator_plan = Some(CoordinatorPlan {
        target_node: Some(node_record("n1", 1, true).instance),
        ..CoordinatorPlan::default()
    });
    rig.store.add_operation(view.clone());
    view
}

#[tokio::test]
async fn a_pass_settles_the_toolkit_and_completes() {
    let rig = Rig::new();
    let view = toolkit_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().toolkit_build = Some(Ok(build(NodeToolkitBuildState::Ready)));
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.store.state.lock().toolkit_ready[0].0, "tk1");
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Completed
    );
}

#[tokio::test]
async fn a_failed_build_fails_the_toolkit_and_the_operation() {
    let rig = Rig::new();
    let view = toolkit_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().toolkit_build = Some(Ok(build(NodeToolkitBuildState::Failed)));
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.store.state.lock().toolkit_fail[0].1.error, "boom");
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Failed
    );
}

#[tokio::test]
async fn a_lost_lease_sends_nothing() {
    let rig = Rig::new();
    let view = toolkit_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().toolkit_build = Some(Ok(build(NodeToolkitBuildState::Ready)));
    let l = lease(&rig, &view).await;
    l.lose();
    assert!(pass(&rig.ctx, &registry, &l, view).await.is_err());
    assert!(rig.store.state.lock().toolkit_ready.is_empty());
}
