use agentrun_internal_api::models::{
    CoordinatorPlan, Disposition, NetworkPolicyDocument, NetworkPolicyPin, NetworkPolicyReference,
    NodeCancelCreateOutcome, NodeForkSourceRequest, NodeForkSourceSealed, NodeNetworkRequirement,
    NodeOperationPhase, NodeSandboxRecord, OperationKind, TenantVirt,
};

use super::*;
use crate::clock::Clock;
use crate::error::CallError;
use crate::registry::Registry;
use crate::testkit::{Rig, T0, lease, node_record, operation, unanswered};

fn key(node: &str, i: u128) -> NodeInstanceKey {
    node_record(node, i, true).instance
}

fn child(slot: u32, nodes: Vec<NodeInstanceKey>) -> InternalOperationChild {
    InternalOperationChild {
        slot,
        state: OperationChildState::Pending,
        nodes,
        ..InternalOperationChild::default()
    }
}

#[test]
fn dispatch_takes_one_node_in_turn_up_to_the_concurrency() {
    let parent = key("n1", 1);
    let children = vec![
        child(0, vec![key("n1", 1)]),
        child(1, vec![key("n1", 1)]),
        child(2, vec![key("n2", 2)]),
        child(3, vec![key("n2", 2)]),
        child(4, vec![key("n3", 3)]),
    ];
    assert_eq!(
        dispatch_order(&children, &parent, Source::Everywhere, 4),
        vec![0, 2, 4, 1]
    );
    assert_eq!(
        dispatch_order(&children, &parent, Source::ParentOnly, 32),
        vec![0, 1]
    );
    assert!(dispatch_order(&children, &parent, Source::Waiting, 32).is_empty());
}

#[test]
fn a_sent_or_settled_child_is_not_owed() {
    let mut sent = child(0, vec![key("n1", 1)]);
    sent.sandbox_id = Some("x".to_owned());
    assert!(!owed(&sent));
    assert!(unknown(&sent));
    let mut ready = child(1, vec![key("n1", 1)]);
    ready.state = OperationChildState::Ready;
    assert!(!owed(&ready));
    assert!(settled(&ready));
}

fn result(outcome: NodeMaterializeOutcome, retryable: bool) -> CallResult<NodeMaterializeResult> {
    Ok(NodeMaterializeResult {
        outcome,
        slot: 0,
        sandbox: None,
        error: (outcome == NodeMaterializeOutcome::Rejected)
            .then(|| internal_error(InternalErrorCode::CapacityUnavailable, "full", retryable)),
    })
}

#[test]
fn answers_classify() {
    assert_eq!(
        classify(&result(NodeMaterializeOutcome::Ready, false)),
        ChildOutcome::Ready
    );
    assert_eq!(
        classify(&result(NodeMaterializeOutcome::Indeterminate, false)),
        ChildOutcome::Unknown
    );
    assert!(matches!(
        classify(&result(NodeMaterializeOutcome::Rejected, true)),
        ChildOutcome::Refused(_)
    ));
    assert!(matches!(
        classify(&result(NodeMaterializeOutcome::Rejected, false)),
        ChildOutcome::Rejected(_)
    ));
    assert_eq!(classify(&Err(unanswered())), ChildOutcome::Unknown);
    let final_refusal: CallResult<NodeMaterializeResult> = Err(CallError::refused(
        "m",
        400,
        InternalErrorCode::InvalidRequest,
        "bad",
    ));
    assert!(matches!(
        classify(&final_refusal),
        ChildOutcome::Rejected(_)
    ));
}

#[test]
fn a_refusal_before_admission_moves_to_the_next_candidate() {
    let mut c = child(0, vec![key("n2", 2), key("n3", 3)]);
    c.sandbox_id = Some("first".to_owned());
    let refusal = internal_error(InternalErrorCode::CapacityUnavailable, "full", true);
    apply(&mut c, ChildOutcome::Refused(refusal.clone()));
    assert_eq!(c.state, OperationChildState::Pending);
    assert_eq!(c.nodes, vec![key("n3", 3)]);
    assert_eq!(c.sandbox_id, None, "the next node gets another child ID");
    apply(&mut c, ChildOutcome::Refused(refusal));
    assert_eq!(c.state, OperationChildState::Rejected);
}

#[test]
fn the_deadline_rejects_owed_children_and_cancels_unknown_ones() {
    let mut owed_child = child(0, vec![key("n1", 1)]);
    let mut unknown_child = child(1, vec![key("n1", 1)]);
    unknown_child.sandbox_id = Some("u".to_owned());
    let mut done = child(2, vec![key("n1", 1)]);
    done.state = OperationChildState::Ready;
    let mut children = vec![owed_child.clone(), unknown_child.clone(), done];
    assert_eq!(expire(&mut children), vec![1]);
    assert_eq!(children[0].state, OperationChildState::Rejected);
    assert_eq!(
        children[0].error.as_ref().unwrap().code,
        InternalErrorCode::AttemptExpired
    );
    owed_child.state = OperationChildState::Ready;
    unknown_child.state = OperationChildState::Indeterminate;
    unknown_child.error = Some(internal_error(
        InternalErrorCode::AttemptCancelled,
        "owed",
        false,
    ));
    assert!(cancel_owed(&unknown_child));
    assert!(settled(&unknown_child));
}

#[test]
fn a_failed_publication_rejects_children_off_the_parent() {
    let parent = key("n1", 1);
    let mut children = vec![child(0, vec![key("n1", 1)]), child(1, vec![key("n2", 2)])];
    assert!(reject_unservable(
        &mut children,
        &parent,
        Source::PublicationFailed
    ));
    assert_eq!(children[0].state, OperationChildState::Pending);
    assert_eq!(
        children[1].error.as_ref().unwrap().code,
        InternalErrorCode::PublicationFailed
    );
    assert!(!reject_unservable(
        &mut children,
        &parent,
        Source::Everywhere
    ));
}

#[test]
fn a_fork_completes_with_a_ready_child_and_fails_with_none() {
    let mut ready = child(0, vec![]);
    ready.state = OperationChildState::Ready;
    assert_eq!(completion(&[ready]).0, OperationStatus::Completed);
    let mut rejected = child(0, vec![]);
    rejected.state = OperationChildState::Rejected;
    rejected.error = Some(internal_error(
        InternalErrorCode::AttemptExpired,
        "late",
        false,
    ));
    let (status, error) = completion(&[rejected]);
    assert_eq!(status, OperationStatus::Failed);
    assert_eq!(error.unwrap().code, InternalErrorCode::AttemptExpired);
}

#[test]
fn a_snapshot_completes_once_ready_and_fails_with_its_source_or_publication() {
    use ArtifactProgressState as P;
    assert_eq!(
        snapshot_completion(Some(P::Ready), true, None).0,
        OperationStatus::Completed
    );
    assert_eq!(
        snapshot_completion(Some(P::Sealed), false, None).0,
        OperationStatus::Completed
    );
    let (status, error) = snapshot_completion(Some(P::PublicationFailed), true, None);
    assert_eq!(status, OperationStatus::Failed);
    assert_eq!(error.unwrap().code, InternalErrorCode::PublicationFailed);
    let source = internal_error(InternalErrorCode::LifecycleConflict, "paused", false);
    let (status, error) = snapshot_completion(None, true, Some(source));
    assert_eq!(status, OperationStatus::Failed);
    assert_eq!(error.unwrap().code, InternalErrorCode::LifecycleConflict);
}

/// The authority of a tenant at `epoch` whose ceiling is at `version`.
fn authority(epoch: u64, version: Option<u32>) -> NodeNetworkAuthority {
    NodeNetworkAuthority {
        mandatory_epoch: epoch,
        ceiling: version.map(|version| pin("ceiling", version)),
    }
}

fn pin(policy: &str, version: u32) -> NetworkPolicyPin {
    NetworkPolicyPin {
        reference: NetworkPolicyReference {
            policy_id: policy.to_owned(),
            version: format!("v{version}"),
        },
        content_digest: format!("sha256:{policy}-{version}"),
    }
}

#[test]
fn a_child_starts_under_the_ceiling_the_fork_read_and_the_rest_of_its_parent_s_network() {
    let document: NetworkPolicyDocument = serde_json::from_value(serde_json::json!({
        "allow": {"mode": "none"},
        "deny": []
    }))
    .unwrap();
    let mut parent = NodeSandboxRecord::default();
    let network = &mut parent.effective_network;
    network.adapter_profile_version = 3;
    network.required_capabilities = vec![NodeNetworkRequirement::Dns];
    network.dns = Some(
        serde_json::from_value(serde_json::json!({"servers": [{"address": "192.0.2.53"}]}))
            .unwrap(),
    );
    network.policy = NetworkPolicyBinding {
        restrictions: vec![pin("own", 7)],
        grants: Some(vec![pin("grant", 1)]),
        inline_digest: Some("sha256:inline".to_owned()),
        ..NetworkPolicyBinding::default()
    };
    let sealed = NodeForkSourceSealed {
        network_policy_content: Some(document.clone()),
        ..NodeForkSourceSealed::default()
    };
    for old in [authority(3, Some(1)), authority(3, None)] {
        parent.effective_network.policy.mandatory_epoch = old.mandatory_epoch;
        parent.effective_network.policy.ceiling = old.ceiling;
        let child = child_network(&parent, &sealed, &authority(4, Some(2)));
        assert_eq!(child.policy.mandatory_epoch, 4);
        assert_eq!(child.policy.ceiling, Some(pin("ceiling", 2)));
        assert_eq!(child.policy.restrictions, vec![pin("own", 7)]);
        assert_eq!(child.policy.grants, Some(vec![pin("grant", 1)]));
        assert_eq!(child.policy.inline_digest.as_deref(), Some("sha256:inline"));
        assert_eq!(child.inline.as_ref(), Some(&document));
        assert_eq!(child.adapter_profile_version, 3);
        assert_eq!(
            child.required_capabilities,
            vec![NodeNetworkRequirement::Dns]
        );
        assert_eq!(child.dns, parent.effective_network.dns);
    }
}

#[tokio::test]
async fn a_fork_whose_plan_names_no_authority_or_no_kind_ends_before_any_node_is_asked() {
    let without: [fn(&mut CoordinatorPlan); 2] = [
        |plan| plan.fork_network_authority = None,
        |plan| plan.fork_virt = None,
    ];
    for left_out in without {
        let (rig, mut view, registry) = fork_rig(vec![child(0, vec![key("n1", 1)])]);
        left_out(view.coordinator_plan.as_mut().unwrap());
        let l = lease(&rig, &view).await;
        pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
        let nodes = rig.nodes.state.lock();
        assert!(nodes.fork_sources.is_empty() && nodes.materialized.is_empty());
        let done = rig.store.operation_view(view.operation_id);
        assert_eq!(done.status, OperationStatus::Failed);
        assert_eq!(done.error.unwrap().code, InternalErrorCode::InvalidRequest);
    }
}

fn fork_rig(children: Vec<InternalOperationChild>) -> (Rig, InternalOperationView, Registry) {
    let rig = Rig::new();
    let mut view = operation(OperationKind::Fork, 11);
    view.sandbox_id = Some("parent".to_owned());
    view.request_digest = "sha256:fork".to_owned();
    view.children = children;
    let mut source = NodeForkSourceRequest {
        artifact_id: "fork-ck".to_owned(),
        ..NodeForkSourceRequest::default()
    };
    source.mutation.operation_id = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(500));
    view.coordinator_plan = Some(CoordinatorPlan {
        source_node: Some(key("n1", 1)),
        fork_source_request: Some(source),
        fork_network_authority: Some(authority(4, Some(2))),
        fork_virt: Some(TenantVirt::Pvm),
        accepted_at: T0 as u64,
        ..CoordinatorPlan::default()
    });
    rig.store.add_operation(view.clone());
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    (rig, view, registry)
}

fn sealed_source(rig: &Rig) {
    let d = NodeOperationDisposition {
        disposition: Disposition::Applied,
        phase: NodeOperationPhase::Applied,
        fork_source_sealed: Some(NodeForkSourceSealed {
            sandbox_id: "parent".to_owned(),
            ..NodeForkSourceSealed::default()
        }),
        sandbox: Some(NodeSandboxRecord::default()),
        ..NodeOperationDisposition::default()
    };
    rig.nodes.state.lock().dispositions.insert(
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(500)),
        d,
    );
}

#[tokio::test]
async fn a_fork_captures_its_parent_once_then_sends_its_children() {
    let (rig, view, registry) = fork_rig(vec![
        child(0, vec![key("n1", 1)]),
        child(1, vec![key("n1", 1)]),
    ]);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(
        rig.nodes.state.lock().fork_sources,
        vec!["parent".to_owned()]
    );
    assert!(rig.nodes.state.lock().materialized.is_empty());

    sealed_source(&rig);
    rig.nodes.state.lock().materialize.insert(
        ("n1".to_owned(), 1),
        vec![result(NodeMaterializeOutcome::Rejected, false)],
    );
    let view = rig.store.operation_view(view.operation_id);
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let nodes = rig.nodes.state.lock();
    assert_eq!(nodes.fork_sources.len(), 1, "the parent is captured once");
    assert_eq!(nodes.materialized.len(), 2);
    let ids: Vec<_> = nodes
        .materialized
        .iter()
        .map(|(_, r)| r.sandbox_id.clone())
        .collect();
    assert_ne!(ids[0], ids[1], "each slot has its own child ID");
    assert!(nodes.materialized.iter().all(|(_, r)| {
        r.network.policy.mandatory_epoch == 4 && r.network.policy.ceiling == Some(pin("ceiling", 2))
    }));
    assert!(
        nodes
            .materialized
            .iter()
            .all(|(_, r)| r.source.kind == AuthorizedArtifactKind::Sealed)
    );
    assert_eq!(
        nodes.releases,
        vec![("n1".to_owned(), "fork-ck".to_owned())],
        "the checkpoint is released before completion"
    );
    drop(nodes);
    let done = rig.store.operation_view(view.operation_id);
    assert_eq!(done.status, OperationStatus::Completed);
    assert_eq!(done.children[0].state, OperationChildState::Ready);
    assert_eq!(done.children[1].state, OperationChildState::Rejected);
    assert_eq!(rig.store.state.lock().seals[0].0, "fork-ck");
}

/// A worker that dies in its pass over the children: all three run, and only the first was
/// recorded.
#[tokio::test]
async fn the_next_worker_finishes_a_fork_and_makes_no_child_twice() {
    let nodes = || vec![key("n1", 1)];
    let (rig, view, registry) = fork_rig(vec![
        child(0, nodes()),
        child(1, nodes()),
        child(2, nodes()),
    ]);
    sealed_source(&rig);
    let first = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &first, view.clone())
        .await
        .unwrap();
    // The store as it stood before the second child was recorded.
    let mut left = view.clone();
    left.children[0] = rig.store.operation_view(view.operation_id).children[0].clone();
    assert_eq!(left.children[0].state, OperationChildState::Ready);
    let held = left.clone();
    rig.store
        .state
        .lock()
        .operations
        .insert(view.operation_id, held);

    rig.clock.advance(61_000);
    let next = lease(&rig, &view).await;
    assert_eq!(next.fence(), first.fence() + 1);
    pass(&rig.ctx, &registry, &next, left).await.unwrap();
    let done = rig.store.operation_view(view.operation_id);
    assert_eq!(done.status, OperationStatus::Completed);
    assert!(
        done.children
            .iter()
            .all(|child| child.state == OperationChildState::Ready)
    );
    let sent = &rig.nodes.state.lock().materialized;
    // Each is asked for the kind that the tenant requires.
    let kinds = sent.iter().map(|(_, request)| request.virt);
    assert!(kinds.into_iter().all(|virt| virt == TenantVirt::Pvm));
    let ids_of = |slot: u32| -> Vec<&String> {
        let of = sent.iter().filter(|(_, request)| request.slot == slot);
        of.map(|(_, request)| &request.sandbox_id).collect()
    };
    assert_eq!(ids_of(0).len(), 1, "a child on record is not sent again");
    for slot in [1, 2] {
        // The node answers a child it already runs by its ID.
        let ids = ids_of(slot);
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert_eq!(ids[0], ids[1]);
    }
}

#[tokio::test]
async fn an_unanswered_release_keeps_the_fork_open() {
    let (rig, view, registry) = fork_rig(vec![child(0, vec![key("n1", 1)])]);
    sealed_source(&rig);
    rig.nodes.state.lock().release_fails = true;
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_ne!(
        rig.store.operation_view(view.operation_id).status,
        OperationStatus::Completed
    );
}

#[tokio::test]
async fn past_the_child_deadline_an_unanswered_cancel_is_owed_as_a_notice() {
    let mut unknown_child = child(0, vec![key("n1", 1)]);
    unknown_child.sandbox_id = Some("child-0".to_owned());
    unknown_child.state = OperationChildState::Indeterminate;
    let mut late = child(1, vec![key("n1", 1)]);
    late.sandbox_id = Some("child-1".to_owned());
    let (rig, view, registry) = fork_rig(vec![unknown_child, late]);
    sealed_source(&rig);
    rig.nodes
        .state
        .lock()
        .cancel_answer
        .insert("child-0".to_owned(), None);
    rig.nodes
        .state
        .lock()
        .cancel_answer
        .insert("child-1".to_owned(), Some(NodeCancelCreateOutcome::Ready));
    let l = lease(&rig, &view).await;
    rig.clock.advance(601_000);
    let l = crate::reconcile::Lease::fixed(
        view.operation_id,
        "pass-a",
        l.fence(),
        rig.ctx.clock.monotonic() + std::time::Duration::from_secs(60),
        rig.ctx.clock.clone(),
    );
    rig.store.state.lock().leases.insert(
        view.operation_id,
        ("pass-a".to_owned(), l.fence(), rig.clock.now_ms() + 60_000),
    );
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let s = rig.store.state.lock();
    assert_eq!(s.owed.len(), 1);
    assert_eq!(s.owed[0].kind, NodeNoticeKind::CancelForkChild);
    assert_eq!(s.owed[0].subject, "child-0");
    let done = &s.operations[&view.operation_id];
    assert_eq!(done.status, OperationStatus::Completed);
    assert_eq!(done.children[1].state, OperationChildState::Ready);
    assert!(cancel_owed(&done.children[0]));
}
