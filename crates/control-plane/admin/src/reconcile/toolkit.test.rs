use agentrun_internal_api::models::{
    ArtifactStageRequest, CoordinatorPlan, InternalErrorCode, NodeToolkitBuild,
    NodeToolkitBuildRequest, NodeToolkitBuildState, NodeToolkitFormat, NodeToolkitOwner,
    NodeToolkitSource, OperationKind, OperationStatus, ToolkitBuildPlan,
};
use agentrun_internal_api::seal::SealKeys;

use super::*;
use crate::config::Settings;
use crate::registry::Registry;
use crate::testkit::{
    ManualClock, Rig, T0, die_at_each_call, lease, node_record, operation, refused, retryable,
    unanswered,
};

fn build(state: NodeToolkitBuildState) -> NodeToolkitBuild {
    NodeToolkitBuild {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        state,
        digest: Some("sha256:aa".to_owned()),
        size_bytes: Some(10),
        origin_id: Some("o".to_owned()),
        origin: Some("k".to_owned()),
        error: Some("boom".to_owned()),
    }
}

#[test]
fn a_ready_build_settles_ready() {
    let b = build(NodeToolkitBuildState::Ready);
    assert_eq!(
        judge(Some(Ok(&b)), T0, T0, None, None),
        Verdict::Ready {
            digest: "sha256:aa".to_owned(),
            size_bytes: 10,
            origin_id: "o".to_owned(),
            origin: "k".to_owned()
        }
    );
}

#[test]
fn a_ready_build_without_its_image_fails() {
    let mut b = build(NodeToolkitBuildState::Ready);
    b.digest = None;
    assert!(matches!(
        judge(Some(Ok(&b)), T0, T0, None, None),
        Verdict::Failed(_)
    ));
}

#[test]
fn a_building_or_unreachable_node_waits() {
    let b = build(NodeToolkitBuildState::Building);
    assert_eq!(
        judge(Some(Ok(&b)), T0, T0 + 600_000, None, None),
        Verdict::Wait
    );
    assert_eq!(
        judge(Some(Err(&unanswered())), T0, T0 + 600_000, None, None),
        Verdict::Wait
    );
    // A minute past the build's deadline neither is waited for any more.
    let ends_by = Some(T0 + 300_000);
    for answer in [Ok(&b), Err(&unanswered())] {
        let at = |now| judge(Some(answer), T0, now, ends_by, None);
        assert_eq!(at(T0 + 360_000), Verdict::Wait);
        assert!(matches!(at(T0 + 360_001), Verdict::Failed(_)));
    }
}

#[test]
fn no_result_fails_only_past_thirty_seconds() {
    let missing = refused(InternalErrorCode::NotFound, 404);
    assert_eq!(
        judge(Some(Err(&missing)), T0, T0 + 30_000, None, None),
        Verdict::Wait
    );
    assert!(matches!(
        judge(Some(Err(&missing)), T0, T0 + 30_001, None, None),
        Verdict::Failed(_)
    ));
    assert!(matches!(
        judge(None, T0, T0 + 30_001, None, None),
        Verdict::Failed(_)
    ));
}

#[test]
fn a_build_the_worker_can_send_is_sent_until_its_deadline() {
    let missing = refused(InternalErrorCode::NotFound, 404);
    let deadline = Some(T0 + 300_000);
    assert_eq!(
        judge(Some(Err(&missing)), T0, T0, None, deadline),
        Verdict::Send
    );
    assert_eq!(
        judge(Some(Err(&missing)), T0, T0 + 299_999, None, deadline),
        Verdict::Send,
        "past the 30 s grace"
    );
    assert!(matches!(
        judge(Some(Err(&missing)), T0, T0 + 300_000, None, deadline),
        Verdict::Failed(_)
    ));
    // A node no longer admitted is sent nothing.
    assert_eq!(judge(None, T0, T0, None, deadline), Verdict::Wait);
    assert!(matches!(
        judge(None, T0, T0 + 30_001, None, deadline),
        Verdict::Failed(_)
    ));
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
async fn a_failed_build_fails_the_operation_with_the_build_s_words() {
    let rig = Rig::new();
    let view = toolkit_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().toolkit_build = Some(Ok(build(NodeToolkitBuildState::Failed)));
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    let error = failed.error.unwrap();
    assert_eq!(error.message, "boom", "the store keeps it on the toolkit");
    assert_eq!(error.public_detail.as_deref(), Some("boom"));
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

// ---- a build whose send failed

const KEY: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";
const OTHER_KEY: &str = "QEFCQ0RFRkdISUpLTE1OT1BRUlNUVVZXWFlaW1xdXl8";

fn source() -> NodeToolkitSource {
    NodeToolkitSource {
        url: "https://tools.example.com/kit.tar?X-Amz-Signature=presigned".to_owned(),
        endpoint: None,
        region: Some("eu-1".to_owned()),
        access_key_id: Some("AKIDEXAMPLE".to_owned()),
        secret_access_key: Some("s3cr3t".to_owned()),
        session_token: None,
    }
}

/// The build as the API server records it: no key and no query, its deadline 300 s past `T0`.
fn recorded() -> NodeToolkitBuildRequest {
    NodeToolkitBuildRequest {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        toolkit: "tk1".to_owned(),
        tenant_id: "tenant01".to_owned(),
        source: NodeToolkitSource {
            url: "https://tools.example.com/kit.tar".to_owned(),
            region: Some("eu-1".to_owned()),
            ..NodeToolkitSource::default()
        },
        format: NodeToolkitFormat::Tar,
        extract: true,
        owner: NodeToolkitOwner { uid: 0, gid: 0 },
        max_image_bytes: 20 << 20,
        deadline_ms: u64::try_from(T0 + 300_000).unwrap(),
        allowed_hosts: vec!["tools.example.com".to_owned()],
    }
}

/// A toolkit build whose plan keeps its source sealed under `sealed_with`, on a rig whose worker
/// holds `held`; the node keeps no result of the build.
fn sealed_op(sealed_with: &str, held: &str) -> (Rig, InternalOperationView, Registry) {
    let held = SealKeys::parse(held).unwrap();
    let rig = Rig::build(Settings::default(), held, ManualClock::following());
    let request = recorded();
    let sealed = SealKeys::parse(sealed_with)
        .unwrap()
        .seal(&NodeToolkitBuildRequest {
            source: source(),
            ..request.clone()
        })
        .unwrap();
    let mut view = operation(OperationKind::ToolkitBuild, 1);
    view.artifact_stage = Some(ArtifactStageRequest {
        artifact_id: "tk1".to_owned(),
        ..ArtifactStageRequest::default()
    });
    view.coordinator_plan = Some(CoordinatorPlan {
        target_node: Some(node_record("n1", 1, true).instance),
        toolkit_build: Some(ToolkitBuildPlan {
            request,
            sealed_source: sealed,
        }),
        ..CoordinatorPlan::default()
    });
    rig.store.add_operation(view.clone());
    rig.nodes.state.lock().toolkit_build = Some(Err(refused(InternalErrorCode::NotFound, 404)));
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    (rig, view, registry)
}

#[tokio::test]
async fn a_build_whose_send_failed_completes_without_a_caller_retry() {
    let (rig, view, registry) = sealed_op(KEY, KEY);
    // Past the grace a build the worker cannot send would fail at: this one is sent again.
    rig.clock.advance(45_000);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    {
        let s = rig.nodes.state.lock();
        assert_eq!(s.toolkit_sends.len(), 1);
        let (node, sent) = &s.toolkit_sends[0];
        assert_eq!(node, "n1");
        assert_eq!(sent.source, source(), "the whole source, key and query");
        assert_eq!(
            NodeToolkitBuildRequest {
                source: recorded().source,
                ..sent.clone()
            },
            recorded(),
            "the build as recorded"
        );
    }
    let open = rig.store.operation_view(view.operation_id);
    assert_eq!(open.status, OperationStatus::Accepted);
    // The node built it: the next pass settles it, with no caller in between.
    rig.nodes.state.lock().toolkit_build = Some(Ok(build(NodeToolkitBuildState::Ready)));
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().toolkit_sends.len(), 1);
    assert_eq!(rig.store.state.lock().toolkit_ready[0].0, "tk1");
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Completed
    );
}

/// The node that the plan names left the cell: another that builds toolkits takes the build, the
/// same one at every pass, and one that builds none is not asked.
#[tokio::test]
async fn a_build_whose_node_left_goes_to_another_that_builds() {
    let (rig, view, _) = sealed_op(KEY, KEY);
    let node = |name: &str, n: u128, builds: bool| {
        let mut record = node_record(name, n, true);
        if builds {
            record.capabilities = vec!["build.toolkit".to_owned()];
        }
        record
    };
    let mut gone = node("n1", 1, true);
    gone.admitted = false;
    let others = vec![
        gone,
        node("n2", 2, true),
        node("n3", 3, true),
        node("n4", 4, false),
    ];
    let registry = Registry::from_records(others);
    let l = lease(&rig, &view).await;
    for _ in 0..2 {
        pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    }
    let sent: Vec<_> = {
        let state = rig.nodes.state.lock();
        state.toolkit_sends.iter().map(|(n, _)| n.clone()).collect()
    };
    assert!(sent[0] == "n2" || sent[0] == "n3", "{sent:?}");
    assert_eq!(sent, [sent[0].clone(), sent[0].clone()]);

    // Where no other builds, the build waits for one until its deadline.
    let alone = Registry::from_records(vec![node("n4", 4, false)]);
    let (rig, view, _) = sealed_op(KEY, KEY);
    rig.clock.advance(45_000);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &alone, &l, view.clone()).await.unwrap();
    let open = rig.store.operation_view(view.operation_id);
    assert_eq!(open.status, OperationStatus::Accepted);
    assert_eq!(rig.nodes.state.lock().toolkit_sends.len(), 0);
}

#[tokio::test]
async fn a_node_still_busy_is_asked_again_next_pass() {
    let (rig, view, registry) = sealed_op(KEY, KEY);
    rig.nodes.state.lock().toolkit_send =
        Some(Err(retryable(InternalErrorCode::CapacityUnavailable)));
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    rig.nodes.state.lock().toolkit_send = Some(Err(unanswered()));
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().toolkit_sends.len(), 2);
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Accepted
    );
}

#[tokio::test]
async fn a_send_the_node_refuses_for_good_fails_the_build() {
    let (rig, view, registry) = sealed_op(KEY, KEY);
    rig.nodes.state.lock().toolkit_send =
        Some(Err(refused(InternalErrorCode::InvalidRequest, 400)));
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert!(!failed.error.unwrap().message.contains("s3cr3t"));
}

#[tokio::test]
async fn a_build_past_its_deadline_is_not_sent_and_fails() {
    let (rig, view, registry) = sealed_op(KEY, KEY);
    rig.clock.advance(300_000);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert!(rig.nodes.state.lock().toolkit_sends.is_empty());
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(
        failed.error.unwrap().message,
        "the build did not end before its deadline"
    );
}

#[tokio::test]
async fn a_seal_under_a_key_not_held_is_left_to_the_caller() {
    let (rig, view, registry) = sealed_op(KEY, OTHER_KEY);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert!(rig.nodes.state.lock().toolkit_sends.is_empty());
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Accepted,
        "within the grace"
    );
    rig.clock.advance(30_001);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert!(rig.nodes.state.lock().toolkit_sends.is_empty());
    assert_eq!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Failed
    );
}

#[tokio::test]
async fn a_lost_lease_sends_no_build() {
    let (rig, view, registry) = sealed_op(KEY, KEY);
    let l = lease(&rig, &view).await;
    l.lose();
    assert!(pass(&rig.ctx, &registry, &l, view).await.is_err());
    assert!(rig.nodes.state.lock().toolkit_sends.is_empty());
}

/// A worker may die between any two of its calls: the next one sends the build that never
/// arrived, and the toolkit is ready with its operation.
#[tokio::test(start_paused = true)]
async fn a_worker_may_die_at_any_call_of_a_toolkit_build() {
    let build_of = || {
        let (rig, view, _) = sealed_op(KEY, KEY);
        rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
        rig.nodes.state.lock().toolkit_made = Some(build(NodeToolkitBuildState::Ready));
        (rig, view.operation_id)
    };
    let calls = die_at_each_call(build_of, |rig, view, after| {
        assert_eq!(view.status, OperationStatus::Completed);
        assert!(after <= 30, "{after} s");
        let ready = &rig.store.state.lock().toolkit_ready;
        assert!(!ready.is_empty());
        let of = |r: &(String, ToolkitReadyRequest)| (r.0.clone(), r.1.digest.clone());
        assert!(ready.iter().all(|r| of(r) == of(&ready[0])));
        let sends = &rig.nodes.state.lock().toolkit_sends;
        assert!(sends.iter().all(|s| *s == sends[0]));
    });
    assert!(calls.await > 6);
}
