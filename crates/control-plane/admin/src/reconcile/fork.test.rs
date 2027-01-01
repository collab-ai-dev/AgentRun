use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_internal_api::models::{
    ArtifactManifest, ArtifactStageRequest, ArtifactState, CoordinatorPlan, NetworkPolicyDocument,
    NetworkPolicyPin, NetworkPolicyReference, NodeCancelCreateOutcome, NodeForkSourceRequest,
    NodeForkSourceSealed, NodeNetworkRequirement, NodePublicationPhase, NodePublicationStatus,
    NodeSandboxRecord, NodeToolkitBuild, NodeToolkitBuildState, OperationKind,
    OperationUpdateRequest, RestoreFormat, SandboxIdleReclaimRequest, SandboxMemoryGuardRequest,
    TenantVirt,
};

use super::*;
use crate::clock::Clock;
use crate::config::Settings;
use crate::error::CallError;
use crate::registry::Registry;
use crate::testkit::{
    Passes, Rig, T0, capture, die_at_each_call, lease, node_record, operation, unanswered,
};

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

/// A child that the operation's record names at its node.
fn named(slot: u32, node: NodeInstanceKey) -> InternalOperationChild {
    InternalOperationChild {
        sandbox_id: Some(format!("child-{slot}")),
        ..child(slot, vec![node])
    }
}

/// The order in which children are sent whose calls never end, at most `limit`.
fn order(
    children: &[InternalOperationChild],
    parent: &NodeInstanceKey,
    source: Source,
    limit: usize,
) -> Vec<u32> {
    let mut calls = BTreeMap::new();
    let mut sent: Vec<u32> = Vec::new();
    while sent.len() < limit {
        let next = next_to_send(children, parent, source, &calls, |slot| {
            sent.contains(&slot)
        });
        let Some(slot) = next else {
            break;
        };
        let child = children.iter().find(|c| c.slot == slot).unwrap();
        *calls
            .entry(NodeIdentity::of_key(&child.nodes[0]))
            .or_default() += 1;
        sent.push(slot);
    }
    sent
}

#[test]
fn the_node_with_the_fewest_calls_takes_the_next_child() {
    let parent = key("n1", 1);
    let children = vec![
        named(0, key("n1", 1)),
        named(1, key("n1", 1)),
        named(2, key("n2", 2)),
        named(3, key("n2", 2)),
        named(4, key("n3", 3)),
        // Nobody could tell which node may run it.
        child(5, vec![key("n4", 4)]),
    ];
    let everywhere = |limit| order(&children, &parent, Source::Everywhere, limit);
    assert_eq!(everywhere(4), vec![0, 2, 4, 1]);
    for source in [Source::ParentOnly, Source::PublicationFailed] {
        assert_eq!(order(&children, &parent, source, 32), vec![0, 1]);
    }
    assert!(order(&children, &parent, Source::Waiting, 32).is_empty());
}

#[test]
fn one_node_starts_eight_children_of_a_fork_at_once() {
    let parent = key("n1", 1);
    let children: Vec<_> = (0..20).map(|slot| named(slot, parent.clone())).collect();
    let sent = order(&children, &parent, Source::ParentOnly, 32);
    assert_eq!(sent, (0..8).collect::<Vec<u32>>());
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

fn refusal(code: InternalErrorCode) -> CallResult<NodeMaterializeResult> {
    Ok(NodeMaterializeResult {
        outcome: NodeMaterializeOutcome::Rejected,
        slot: 0,
        sandbox: None,
        error: Some(internal_error(code, "no", false)),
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
        ChildOutcome::Unknown("it cannot tell".to_owned())
    );
    let unknown = |result| matches!(classify(&result), ChildOutcome::Unknown(_));
    assert!(unknown(Err(unanswered())));
    // A proxy that answers for the node says nothing about the child.
    let proxy: CallResult<NodeMaterializeResult> = Err(CallError::Decode {
        what: "m",
        reason: "a page that is not JSON".to_owned(),
        location: snafu::location!(),
    });
    assert!(unknown(proxy));
}

#[test]
fn the_code_of_a_refusal_says_what_follows_whatever_its_retryable_flag() {
    use AfterRefusal::{EndChild, NextCandidate, SameNodeLater};
    use InternalErrorCode as C;
    let table = [
        (C::CapacityUnavailable, NextCandidate),
        (C::UnsupportedCombination, NextCandidate),
        (C::ArtifactUnavailable, NextCandidate),
        (C::PublicationFailed, NextCandidate),
        (C::SnapshotNotReady, NextCandidate),
        (C::SnapshotNotRestorable, NextCandidate),
        (C::NotFound, NextCandidate),
        (C::NotHere, NextCandidate),
        (C::Unauthenticated, NextCandidate),
        (C::Forbidden, NextCandidate),
        (C::NodeRegistrationRequired, NextCandidate),
        (C::NodeTagConflict, NextCandidate),
        (C::NodeTagTaken, NextCandidate),
        (C::RevisionGap, NextCandidate),
        (C::NoWarm, NextCandidate),
        (C::StockHeld, NextCandidate),
        (C::WarmCeiling, NextCandidate),
        (C::WarmNotReady, NextCandidate),
        (C::LifecycleConflict, SameNodeLater),
        (C::OwnerUnavailable, SameNodeLater),
        (C::Restoring, SameNodeLater),
        (C::CreateOutcomeAmbiguous, SameNodeLater),
        (C::OperationOutcomeAmbiguous, SameNodeLater),
        (C::Internal, SameNodeLater),
        (C::InvalidRequest, EndChild),
        (C::QuotaExceeded, EndChild),
        (C::AuthEpochConflict, EndChild),
        (C::AttemptCancelled, EndChild),
        (C::AttemptExpired, EndChild),
        (C::Gone, EndChild),
        (C::IdempotencyConflict, EndChild),
        (C::OperationSuperseded, EndChild),
        (C::AnchorSuperseded, EndChild),
        (C::NotCapturable, EndChild),
        (C::SandboxNotReady, EndChild),
        (C::ExplicitResumeRequired, EndChild),
    ];
    for (code, follows) in table {
        assert_eq!(after_refusal(code), follows, "{code}");
        let answered = classify(&refusal(code));
        let failed = classify(&Err(CallError::refused("m", 503, code, "no")));
        for outcome in [answered, failed] {
            let found = match outcome {
                ChildOutcome::Refused(_) => NextCandidate,
                ChildOutcome::Unknown(_) => SameNodeLater,
                ChildOutcome::Rejected(_) => EndChild,
                ChildOutcome::Ready => panic!("a refusal reads as ready"),
            };
            assert_eq!(found, follows, "{code}");
        }
    }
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
fn a_child_whose_cancel_is_owed_is_settled_and_an_unknown_one_is_to_cancel() {
    let mut unknown_child = child(1, vec![key("n1", 1)]);
    unknown_child.sandbox_id = Some("u".to_owned());
    let mut owed_cancel = unknown_child.clone();
    owed_cancel.slot = 2;
    owed_cancel.state = OperationChildState::Indeterminate;
    owed_cancel.error = Some(internal_error(
        InternalErrorCode::AttemptCancelled,
        "owed",
        false,
    ));
    assert!(cancel_owed(&owed_cancel) && settled(&owed_cancel));
    let children = [child(0, vec![key("n1", 1)]), unknown_child, owed_cancel];
    assert_eq!(to_cancel(&children), vec![1]);
}

#[test]
fn a_failed_publication_sends_to_the_parent_every_child_that_may_run_there() {
    let parent = key("n1", 1);
    let others = |n: u128| -> Vec<NodeInstanceKey> { (2..2 + n).map(|i| key("n", i)).collect() };
    let mut children: Vec<_> = (0..6)
        .map(|slot| {
            // The parent's node first for three of them, last for the others.
            let mut nodes = others(4);
            nodes.insert(if slot < 3 { 0 } else { 4 }, parent.clone());
            child(slot, nodes)
        })
        .collect();
    children.push(child(6, others(2)));
    assert!(settle_unpublished(&mut children, &parent));
    for c in &children[..6] {
        assert_eq!(c.state, OperationChildState::Pending);
        assert_eq!(c.nodes, vec![parent.clone()]);
    }
    assert_eq!(
        children[6].error.as_ref().unwrap().code,
        InternalErrorCode::PublicationFailed
    );
    assert!(
        !settle_unpublished(&mut children, &parent),
        "nothing is left"
    );
}

#[test]
fn a_child_goes_past_the_candidates_that_left_the_cell_and_never_past_one_that_took_it() {
    let registry = Registry::from_records(vec![
        node_record("gone", 1, false),
        node_record("live", 2, true),
    ]);
    let gone = key("gone", 1);
    let live = key("live", 2);
    let mut sent = child(2, vec![gone.clone(), live.clone()]);
    sent.sandbox_id = Some("s".to_owned());
    let mut silent = child(3, vec![live.clone()]);
    silent.sandbox_id = Some("t".to_owned());
    silent.state = OperationChildState::Indeterminate;
    let mut children = vec![
        child(0, vec![gone.clone(), key("never", 9), live.clone()]),
        child(1, vec![gone.clone()]),
        sent,
        silent,
    ];
    assert!(follow_registry(&mut children, &registry));
    assert_eq!(children[0].nodes, vec![live]);
    for c in &children[1..3] {
        assert_eq!(c.state, OperationChildState::Rejected);
        let error = c.error.as_ref().unwrap();
        assert_eq!(error.code, InternalErrorCode::OwnerUnavailable);
    }
    assert!(
        children[1]
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("all 1")
    );
    assert_eq!(children[3].state, OperationChildState::Indeterminate);
    assert!(!follow_registry(&mut children, &registry));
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
    let view = fork_view(children);
    rig.store.add_operation(view.clone());
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    (rig, view, registry)
}

fn fork_view(children: Vec<InternalOperationChild>) -> InternalOperationView {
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
    view
}

fn id11() -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(OPERATION.to_be_bytes())
}

fn published() -> NodePublicationStatus {
    NodePublicationStatus {
        artifact_id: "fork-ck".to_owned(),
        phase: NodePublicationPhase::Published,
        manifest: Some(ArtifactManifest::default()),
        manifest_digest: Some("sha256:00".to_owned()),
        durable_location: Some("origin://o/roots/x".to_owned()),
        copies: Some(Vec::new()),
        object_count: Some(0),
        ..NodePublicationStatus::default()
    }
}

/// The published checkpoint, with all that a child on another node restores by.
fn ready_record() -> InternalArtifactRecord {
    let some = || Some("x".to_owned());
    InternalArtifactRecord {
        artifact_id: "fork-ck".to_owned(),
        manifest_digest: some(),
        compatibility_fingerprint: some(),
        cpu_template: some(),
        restore_format: Some(RestoreFormat::default()),
        agent_wire: some(),
        boot_fingerprint: some(),
        ready_revision: Some(1),
        durable_locations: vec!["origin://o/roots/x".to_owned()],
        ..InternalArtifactRecord::default()
    }
}

/// Lets the fork's checkpoint be published, and the node answer that it is.
fn publish_ready(rig: &Rig) {
    let mut view = rig.store.operation_view(id11());
    view.requested_completion = RequestedCompletion::ChildrenTerminalAndArtifactReady;
    rig.store.add_operation(view);
    rig.nodes.state.lock().publication = Some(published());
    rig.store.state.lock().ready_record = ready_record();
}

fn sealed_source(rig: &Rig) {
    rig.nodes.state.lock().dispositions.insert(
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(500)),
        capture(true),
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

    let guard = SandboxMemoryGuardRequest { early_kill: false };
    let idle = SandboxIdleReclaimRequest::new(60);
    let mut sealed = capture(true);
    let parent = sealed.sandbox.as_mut().unwrap();
    parent.memory_guard = Some(guard.clone());
    parent.idle_reclaim = Some(idle.clone());
    let source = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(500));
    rig.nodes.state.lock().dispositions.insert(source, sealed);
    rig.nodes.state.lock().materialize.insert(
        ("n1".to_owned(), 1),
        vec![refusal(InternalErrorCode::CapacityUnavailable)],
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
    // The children are guarded and rest as their parent does.
    for (_, sent) in &nodes.materialized {
        assert_eq!(sent.memory_guard.as_ref(), Some(&guard));
        assert_eq!(sent.idle_reclaim.as_ref(), Some(&idle));
    }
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

/// The store holds the checkpoint under another operation, so nothing may start from it.
#[tokio::test]
async fn a_checkpoint_the_store_refuses_starts_no_child_and_leaves_its_node() {
    let (rig, view, registry) = fork_rig(vec![child(0, vec![key("n1", 1)])]);
    let l = lease(&rig, &view).await;
    sealed_source(&rig);
    {
        let mut s = rig.store.state.lock();
        s.seal_conflict = Some("the seal names another operation than the artifact's".to_owned());
        s.ready_record.state = ArtifactState::Staging;
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert!(rig.nodes.state.lock().materialized.is_empty());
    let ended = rig.store.operation_view(view.operation_id);
    assert_eq!(ended.status, OperationStatus::Failed);
    assert_eq!(ended.children[0].state, OperationChildState::Rejected);
    assert_eq!(
        ended.children[0].error.as_ref().unwrap().code,
        InternalErrorCode::LifecycleConflict
    );
    assert_eq!(rig.store.state.lock().owed.len(), 1, "the node drops it");

    // The same refusal of a seal that did land, whose answer was lost, is no refusal.
    let (rig, view, registry) = fork_rig(vec![child(0, vec![key("n1", 1)])]);
    let l = lease(&rig, &view).await;
    sealed_source(&rig);
    {
        let mut s = rig.store.state.lock();
        s.seal_conflict = Some("sealed already".to_owned());
        s.ready_record.state = ArtifactState::Sealed;
        s.ready_record.operation_id = Some(
            capture(true)
                .fork_source_sealed
                .unwrap()
                .artifact
                .operation_id,
        );
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().materialized.len(), 1);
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
async fn an_unanswered_release_is_owed_as_a_notice_and_the_fork_ends() {
    let (rig, view, registry) = fork_rig(vec![child(0, vec![key("n1", 1)])]);
    sealed_source(&rig);
    rig.nodes.state.lock().release_fails = true;
    let l = lease(&rig, &view).await;
    let ended = pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(ended, Outcome::Done);
    let s = rig.store.state.lock();
    assert_eq!(
        s.operations[&view.operation_id].status,
        OperationStatus::Completed
    );
    assert_eq!(s.owed.len(), 1);
    assert_eq!(s.owed[0].kind, NodeNoticeKind::ReleaseKeptCopy);
    assert_eq!(s.owed[0].subject, "fork-ck");
    assert_eq!(s.owed[0].node_id, "n1");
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

// ---- whole forks over the runtime's own time

const OPERATION: u128 = 11;

/// A fork of `children` in a cell of `nodes`, whose parent is captured at `n1`.
fn cell(children: Vec<InternalOperationChild>, nodes: u128) -> (Rig, InternalOperationView) {
    let (rig, view) = open_fork(children, nodes);
    sealed_source(&rig);
    (rig, view)
}

fn open_fork(children: Vec<InternalOperationChild>, nodes: u128) -> (Rig, InternalOperationView) {
    let rig = Rig::live(Settings::default());
    let mut view = fork_view(children);
    view.deadline = Some(T0 + 2_400_000);
    rig.store.add_operation(view.clone());
    rig.store.state.lock().registry = (1..=nodes)
        .map(|n| node_record(&format!("n{n}"), n, true))
        .collect();
    (rig, view)
}

/// Waits until the fork ended; answers it and how many seconds after its acceptance.
async fn ended(rig: &Rig) -> (InternalOperationView, u64) {
    crate::testkit::ended(rig, id11()).await
}

fn ready(view: &InternalOperationView) -> usize {
    let ready = |c: &&InternalOperationChild| c.state == OperationChildState::Ready;
    view.children.iter().filter(ready).count()
}

fn on(node: u128) -> Vec<NodeInstanceKey> {
    vec![key(&format!("n{node}"), node)]
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_costs_a_second_and_makes_no_second_child() {
    let (rig, _) = cell(vec![child(0, on(1)), child(1, on(1))], 1);
    rig.nodes.state.lock().answers_lost.insert(1, 1);
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 2);
    assert!(after <= 3, "{after} s");
    assert_eq!(rig.nodes.state.lock().children.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_worker_that_stops_between_a_send_and_its_answer_leaves_the_child_to_the_next() {
    let (rig, _) = cell(vec![child(0, on(1))], 1);
    let takes = Duration::from_secs(3);
    rig.nodes.state.lock().materialize_takes.insert(0, takes);
    let first = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(first);
    let _next = Passes::start(&rig, "w/2");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 1);
    // The next worker waits for the lease of the first one, then asks the node again.
    assert!(after <= 25, "{after} s");
    assert_eq!(rig.nodes.state.lock().children.len(), 1);
}

/// A worker may die between any two of its calls: the next one ends the fork as it would have, with
/// one sandbox a slot, wherever the first one stopped.
#[tokio::test(start_paused = true)]
async fn a_worker_may_die_at_any_call_of_a_fork() {
    for is_published in [true, false] {
        let fork = || {
            let far = if is_published { 2 } else { 1 };
            let children = vec![child(0, on(1)), child(1, on(1)), child(2, on(far))];
            let (rig, view) = open_fork(children, 2);
            if is_published {
                publish_ready(&rig);
            }
            rig.nodes.state.lock().captures_take = Some(Duration::from_secs(2));
            (rig, view.operation_id)
        };
        let calls = die_at_each_call(fork, |rig, view, after| {
            assert_eq!(view.status, OperationStatus::Completed);
            assert_eq!(ready(view), 3);
            // The capture, and the lease of the worker that died.
            assert!(after <= 25, "{after} s");
            let nodes = rig.nodes.state.lock();
            assert_eq!(nodes.children.len(), 3, "a child was made twice");
            assert!(nodes.cancels.is_empty());
            assert!(nodes.fork_sources.iter().all(|parent| parent == "parent"));
            assert_eq!(nodes.captures.len(), 1, "the parent is captured once");
            // The node gives the checkpoint up, or keeps it as an artifact that is ready.
            let told = [&nodes.releases.len(), &nodes.readied.len()].map(|told| *told > 0);
            assert_eq!(told, [!is_published, is_published]);
            let seals = &rig.store.state.lock().seals;
            assert!(seals.iter().all(|seal| *seal == seals[0]));
        });
        assert!(calls.await > 15);
    }
}

/// A node that refuses a child remembers nothing of it, and has room for it a moment later. The
/// worker that takes the fork over asks the node that the child went on to, not the first one again.
#[tokio::test(start_paused = true)]
async fn a_child_that_went_on_to_the_next_node_is_made_once_wherever_its_worker_dies() {
    let fork = || {
        let (rig, view) = cell(vec![child(0, vec![key("n1", 1), key("n2", 2)])], 2);
        publish_ready(&rig);
        let full = refusal(InternalErrorCode::CapacityUnavailable);
        let first = ("n1".to_owned(), 0);
        rig.nodes.state.lock().materialize.insert(first, vec![full]);
        (rig, view.operation_id)
    };
    let calls = die_at_each_call(fork, |rig, view, _| {
        assert_eq!(view.status, OperationStatus::Completed);
        assert_eq!(ready(view), 1);
        let made: Vec<_> = rig.nodes.state.lock().children.iter().cloned().collect();
        let recorded = view.children[0].sandbox_id.clone();
        assert_eq!(made, Vec::from_iter(recorded), "a child was made twice");
    });
    assert!(calls.await > 5);
}

/// While the store takes no write, no child goes on to a node that the record does not name.
#[tokio::test(start_paused = true)]
async fn a_child_waits_for_the_write_that_names_it_at_its_next_node() {
    let (rig, _) = cell(vec![child(0, vec![key("n1", 1), key("n2", 2)])], 2);
    publish_ready(&rig);
    let full = refusal(InternalErrorCode::CapacityUnavailable);
    {
        let mut nodes = rig.nodes.state.lock();
        nodes.materialize.insert(("n1".to_owned(), 0), vec![full]);
        nodes.materialize_takes.insert(0, Duration::from_secs(2));
    }
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(1)).await;
    rig.store
        .state
        .lock()
        .unavailable
        .insert("update_operation");
    tokio::time::sleep(Duration::from_secs(4)).await;
    let sent = || -> Vec<String> {
        let nodes = rig.nodes.state.lock();
        nodes.materialized.iter().map(|(n, _)| n.clone()).collect()
    };
    assert_eq!(sent(), ["n1"]);
    rig.store
        .state
        .lock()
        .unavailable
        .remove("update_operation");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 1);
    assert_eq!(sent(), ["n1", "n2"]);
    assert!(after <= 10, "{after} s");
}

#[tokio::test(start_paused = true)]
async fn a_child_that_may_run_at_its_node_is_asked_for_again_there() {
    let in_flight = || refusal(InternalErrorCode::LifecycleConflict);
    // Its machine started and its guest did not become ready: the node cannot tell what is left.
    let ambiguous = || {
        let code = InternalErrorCode::OperationOutcomeAmbiguous;
        Err(CallError::refused("m", 503, code, "the guest is not ready"))
    };
    for script in [[(); 3].map(|()| in_flight()), [(); 3].map(|()| ambiguous())] {
        let (rig, _) = cell(vec![child(0, vec![key("n1", 1), key("n2", 2)])], 2);
        publish_ready(&rig);
        let slot = ("n1".to_owned(), 0);
        let script = script.into_iter().collect();
        rig.nodes.state.lock().materialize.insert(slot, script);
        let _worker = Passes::start(&rig, "w/1");
        let (view, _) = ended(&rig).await;
        assert_eq!(ready(&view), 1);
        let nodes = rig.nodes.state.lock();
        assert_eq!(nodes.materialized.len(), 4);
        assert!(nodes.materialized.iter().all(|(node, _)| node == "n1"));
        assert!(nodes.cancels.is_empty());
    }
}

/// Its answer was lost, and it ended before it was asked for again: it is made nowhere else, and
/// the fork does not wait for its deadline.
#[tokio::test(start_paused = true)]
async fn a_child_that_ended_at_its_node_is_rejected_when_the_node_says_so() {
    let (rig, _) = cell(vec![child(0, vec![key("n1", 1), key("n2", 2)])], 2);
    publish_ready(&rig);
    let script = vec![
        refusal(InternalErrorCode::LifecycleConflict),
        refusal(InternalErrorCode::Gone),
    ];
    let slot = ("n1".to_owned(), 0);
    rig.nodes.state.lock().materialize.insert(slot, script);
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    let children = view.children.as_slice();
    assert_eq!(children[0].state, OperationChildState::Rejected);
    assert_eq!(
        children[0].error.as_ref().map(|error| error.code),
        Some(InternalErrorCode::Gone)
    );
    assert!(after <= 5, "{after} s");
    let nodes = rig.nodes.state.lock();
    assert!(nodes.materialized.iter().all(|(node, _)| node == "n1"));
}

/// Three children, the second of which `n1` never answers for; `n2` is free and could take it.
fn one_child_unanswered() -> Rig {
    let both = vec![key("n1", 1), key("n2", 2)];
    let (rig, _) = cell(vec![child(0, on(1)), child(1, both), child(2, on(1))], 2);
    publish_ready(&rig);
    rig.nodes.state.lock().answers_lost.insert(1, usize::MAX);
    rig
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_child_waits_at_its_node_and_holds_up_no_sibling() {
    let rig = one_child_unanswered();
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let view = rig.store.operation_view(id11());
    let states: Vec<_> = view.children.iter().map(|child| child.state).collect();
    use OperationChildState::{Indeterminate, Ready};
    assert_eq!(states, [Ready, Indeterminate, Ready]);
    assert_eq!(view.status, OperationStatus::Running);
    tokio::time::sleep(Duration::from_secs(100)).await;
    let nodes = rig.nodes.state.lock();
    let asked = nodes.materialized.iter().filter(|(_, r)| r.slot == 1);
    let asked: BTreeSet<_> = asked.map(|(node, r)| (node, &r.sandbox_id)).collect();
    assert_eq!(asked.len(), 1, "one ID at one node: {asked:?}");
    assert_eq!(asked.first().unwrap().0, "n1");
    assert!(nodes.materialized.len() > 10, "it is asked for again");
}

/// Who watches the operation tells work that goes on from a node that says nothing.
#[tokio::test(start_paused = true)]
async fn asking_again_without_an_answer_writes_nothing() {
    let rig = one_child_unanswered();
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = rig.store.operation_view(id11());
    let writes = rig.store.state.lock().updates.len();
    let asked = rig.nodes.state.lock().materialized.len();
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(rig.nodes.state.lock().materialized.len() >= asked + 5);
    assert_eq!(rig.store.operation_view(id11()), before);
    assert_eq!(rig.store.state.lock().updates.len(), writes);
}

#[test]
fn a_child_of_unknown_outcome_names_its_node_and_why_until_it_is_known() {
    let said = |answer: &CallResult<NodeMaterializeResult>| {
        let mut asked = child(0, vec![key("n1", 1), key("n2", 2)]);
        assert!(apply(&mut asked, classify(answer)));
        let first = asked.clone();
        assert!(!apply(&mut asked, classify(answer)), "nothing new");
        assert_eq!(asked, first);
        let error = first.error.clone().unwrap();
        assert_eq!(error.code, InternalErrorCode::OperationOutcomeAmbiguous);
        assert_eq!(error.public_detail, None, "no node is named to the tenant");
        assert!(!cancel_owed(&first), "its cancel is still to be asked for");
        assert!(apply(&mut asked, ChildOutcome::Ready));
        assert_eq!(asked.error, None);
        error.message
    };
    let instance = key("n1", 1).instance_uid.to_string();
    let lost = said(&Err(unanswered()));
    let cannot_tell = said(&result(NodeMaterializeOutcome::Indeterminate, false));
    let restoring = said(&refusal(InternalErrorCode::Restoring));
    for (words, cause) in [
        (&lost, unanswered().to_string()),
        (&cannot_tell, "it cannot tell".to_owned()),
        (&restoring, "restoring: no".to_owned()),
    ] {
        assert!(words.contains("n1") && words.contains(&instance), "{words}");
        assert!(words.ends_with(&cause), "{words}");
    }
}

/// Its tenant deleted it: under another ID it would be a second sandbox.
#[tokio::test(start_paused = true)]
async fn a_cancelled_child_is_made_at_no_other_node() {
    let (rig, _) = cell(vec![child(0, vec![key("n1", 1), key("n2", 2)])], 2);
    publish_ready(&rig);
    let cancelled = vec![refusal(InternalErrorCode::AttemptCancelled)];
    let slot = ("n1".to_owned(), 0);
    rig.nodes.state.lock().materialize.insert(slot, cancelled);
    let _worker = Passes::start(&rig, "w/1");
    let (view, _) = ended(&rig).await;
    assert_eq!(view.children[0].state, OperationChildState::Rejected);
    let error = view.children[0].error.as_ref().unwrap();
    assert_eq!(error.code, InternalErrorCode::AttemptCancelled);
    assert_eq!(rig.nodes.state.lock().materialized.len(), 1);
}

#[tokio::test]
async fn past_the_child_deadline_one_pass_ends_every_child_as_its_node_says() {
    let sent = |slot: u32| {
        let mut sent = child(slot, on(1));
        sent.sandbox_id = Some(format!("child-{slot}"));
        sent.state = OperationChildState::Indeterminate;
        sent
    };
    let (rig, mut view, registry) = fork_rig(vec![child(0, on(1)), sent(1), sent(2)]);
    sealed_source(&rig);
    view.coordinator_plan.as_mut().unwrap().accepted_at = (T0 - 601_000) as u64;
    for (child, outcome) in [
        ("child-1", NodeCancelCreateOutcome::Ended),
        ("child-2", NodeCancelCreateOutcome::Ready),
    ] {
        let mut nodes = rig.nodes.state.lock();
        nodes.cancel_answer.insert(child.to_owned(), Some(outcome));
    }
    let l = lease(&rig, &view).await;
    let end = pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(end, Outcome::Done);
    let done = rig.store.operation_view(view.operation_id);
    assert_eq!(done.status, OperationStatus::Completed);
    let said = |c: &InternalOperationChild| (c.state, c.error.as_ref().map(|e| e.code));
    use OperationChildState::{Ready, Rejected};
    assert_eq!(
        done.children.iter().map(said).collect::<Vec<_>>(),
        [
            (Rejected, Some(InternalErrorCode::AttemptExpired)),
            (Rejected, Some(InternalErrorCode::AttemptCancelled)),
            (Ready, None),
        ]
    );
    assert!(rig.nodes.state.lock().materialized.is_empty());
    assert!(
        rig.store
            .state
            .lock()
            .owed
            .iter()
            .all(|n| n.subject == "fork-ck")
    );
}

/// A fork of `children` at `n1` that sends one child at a time.
fn one_by_one(children: u32) -> Rig {
    let rig = Rig::live(Settings {
        fork_child_concurrency: 1,
        ..Settings::default()
    });
    let mut view = fork_view((0..children).map(|slot| child(slot, on(1))).collect());
    view.deadline = Some(T0 + 2_400_000);
    rig.store.add_operation(view);
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    sealed_source(&rig);
    rig
}

#[tokio::test(start_paused = true)]
async fn a_concurrency_of_one_sends_one_child_after_the_other() {
    let rig = one_by_one(4);
    for slot in 0..4 {
        let takes = Duration::from_secs(10);
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert_eq!((ready(&view), after), (4, 40));
    assert_eq!(rig.nodes.state.lock().starting["n1"].1, 1);
}

/// The first child's answer is lost, and the second one takes the only place for half a minute:
/// the pass waits for it, and does not look at its children over and over meanwhile. The test
/// moves the time, for a pass that never waits would keep it from moving by itself.
#[tokio::test(start_paused = true)]
async fn a_child_that_is_due_and_finds_no_place_costs_no_processor() {
    let rig = one_by_one(2);
    {
        let mut nodes = rig.nodes.state.lock();
        nodes.answers_lost.insert(0, 1);
        nodes.materialize_takes.insert(1, Duration::from_secs(30));
    }
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = rig.clock.reads.load(std::sync::atomic::Ordering::SeqCst);
    for _ in 0..200 {
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let reads = rig.clock.reads.load(std::sync::atomic::Ordering::SeqCst) - before;
    assert!(reads < 500, "{reads} looks at the clock in 20 s");
    assert_eq!(rig.nodes.state.lock().materialized.len(), 2);
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 2);
    assert!((30..=33).contains(&after), "{after} s");
}

#[tokio::test(start_paused = true)]
async fn a_lease_that_is_lost_or_in_doubt_sends_no_further_child() {
    for is_taken in [true, false] {
        let rig = one_by_one(10);
        // The renewal of 5 s falls into the third child's start.
        let takes = Duration::from_secs(8);
        rig.nodes.state.lock().materialize_takes.insert(2, takes);
        let _worker = Passes::start(&rig, "w/1");
        tokio::time::sleep(Duration::from_secs(1)).await;
        if is_taken {
            let mut s = rig.store.state.lock();
            let fence = s.leases[&id11()].1 + 1;
            let elsewhere = ("w/2".to_owned(), fence, T0 + 3_600_000);
            s.leases.insert(id11(), elsewhere);
        } else {
            rig.store.state.lock().unavailable.insert("lease_operation");
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(rig.nodes.state.lock().materialized.len(), 3);
    }
}

#[tokio::test(start_paused = true)]
async fn the_child_deadline_passes_between_two_children_of_one_pass() {
    let rig = one_by_one(5);
    for slot in 0..5 {
        let takes = Duration::from_secs(250);
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    // The third one was under way at 600 s, and is not given up.
    assert!((750..=756).contains(&after), "{after} s");
    assert_eq!(ready(&view), 3);
    for child in &view.children[3..] {
        let code = child.error.as_ref().unwrap().code;
        assert_eq!(code, InternalErrorCode::AttemptExpired);
    }
    assert_eq!(rig.nodes.state.lock().materialized.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_child_elsewhere_reads_from_the_parent_s_node_and_one_there_from_its_checkpoint() {
    let (rig, _) = cell(vec![child(0, on(1)), child(1, on(2))], 2);
    publish_ready(&rig);
    let holder = PeerHolder {
        instance: key("n1", 1),
        endpoint_id: "ep-n1".to_owned(),
        direct_addresses: vec!["10.0.0.1:7443".to_owned()],
    };
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        holder: Some(holder.clone()),
        ..published()
    });
    let _worker = Passes::start(&rig, "w/1");
    assert_eq!(ready(&ended(&rig).await.0), 2);
    let nodes = rig.nodes.state.lock();
    let source = |slot: u32| {
        let of = nodes.materialized.iter().find(|(_, r)| r.slot == slot);
        &of.unwrap().1.source
    };
    let (here, elsewhere) = (source(0), source(1));
    assert_eq!(here.kind, AuthorizedArtifactKind::Sealed);
    assert!(
        here.sealed.is_some() && here.ready.is_none(),
        "it names no holder"
    );
    assert_eq!(elsewhere.kind, AuthorizedArtifactKind::Ready);
    assert!(elsewhere.sealed.is_none());
    let read = elsewhere.ready.as_ref().unwrap();
    assert_eq!(read.object_url, "origin://o/roots/x");
    assert_eq!(read.holders, Some(vec![holder]));
}

#[tokio::test(start_paused = true)]
async fn after_a_failed_publication_a_child_starts_at_the_parent_s_node_where_it_may() {
    let there = vec![key("n2", 2), key("n1", 1)];
    let (rig, view) = cell(vec![child(0, there), child(1, on(2)), child(2, on(1))], 2);
    publish_ready(&rig);
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Failed,
        ..published()
    });
    let _worker = Passes::start(&rig, "w/1");
    let (done, _) = ended(&rig).await;
    assert_eq!(done.status, OperationStatus::Completed);
    let error = done.children[1].error.as_ref().unwrap();
    assert_eq!(error.code, InternalErrorCode::PublicationFailed);
    let nodes = rig.nodes.state.lock();
    assert_eq!(nodes.materialized.len(), 2);
    for (node, request) in &nodes.materialized {
        assert_eq!(node, "n1");
        assert_eq!(request.source.kind, AuthorizedArtifactKind::Sealed);
        let made_for_n1 = child_id(&view, T0 as u64, request.slot, &node_record("n1", 1, true));
        assert_eq!(Some(&request.sandbox_id), made_for_n1.as_ref());
        let slot = &done.children[request.slot as usize];
        assert_eq!(slot.state, OperationChildState::Ready);
    }
}

/// Two children of two forks that take a minute each, and a toolkit build that comes meanwhile.
#[tokio::test(start_paused = true)]
async fn a_slow_operation_holds_up_no_other() {
    let (rig, first) = cell(vec![child(0, on(1))], 1);
    let mut second = fork_view(vec![child(1, on(1))]);
    second.operation_id = agentrun_identity::Uuid::from_bytes(12_u128.to_be_bytes());
    rig.store.add_operation(second.clone());
    for slot in [0, 1] {
        let takes = Duration::from_secs(60);
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(rig.nodes.state.lock().starting["n1"].1, 2, "side by side");

    let mut build = operation(OperationKind::ToolkitBuild, 13);
    build.artifact_stage = Some(ArtifactStageRequest {
        artifact_id: "tk1".to_owned(),
        ..ArtifactStageRequest::default()
    });
    build.coordinator_plan = Some(CoordinatorPlan {
        target_node: Some(key("n1", 1)),
        ..CoordinatorPlan::default()
    });
    rig.nodes.state.lock().toolkit_build = Some(Ok(NodeToolkitBuild {
        state: NodeToolkitBuildState::Ready,
        digest: Some("sha256:aa".to_owned()),
        size_bytes: Some(10),
        origin_id: Some("o".to_owned()),
        origin: Some("k".to_owned()),
        ..NodeToolkitBuild::default()
    }));
    rig.store.add_operation(build.clone());
    let (built, after) = crate::testkit::ended(&rig, build.operation_id).await;
    assert_eq!(built.status, OperationStatus::Completed);
    assert!(after <= 16, "{after} s, with both forks under way");
    for id in [first.operation_id, second.operation_id] {
        let (view, after) = crate::testkit::ended(&rig, id).await;
        assert_eq!((ready(&view), after), (1, 60));
    }
    let sent = rig.nodes.state.lock().materialized.len();
    assert_eq!(sent, 2, "a fork under way gets no second pass");
}

#[tokio::test(start_paused = true)]
async fn a_node_silent_for_a_hundred_seconds_still_gives_its_child() {
    let (rig, _) = cell(vec![child(0, on(1))], 1);
    rig.nodes.state.lock().silent.insert("n1".to_owned());
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(100)).await;
    rig.nodes.state.lock().silent.clear();
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 1);
    assert!(after < 200, "{after} s");
}

#[tokio::test(start_paused = true)]
async fn a_child_whose_node_was_replaced_ends_and_is_made_nowhere_else() {
    let (rig, _) = cell(vec![child(0, on(1)), child(1, on(2))], 2);
    // The second child is under way when its node's incarnation is withdrawn.
    publish_ready(&rig);
    rig.nodes.state.lock().answers_lost.insert(1, 1_000);
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(rig.nodes.state.lock().children.len() == 2);
    rig.store.state.lock().registry[1] = node_record("n2", 2, false);
    let (view, after) = ended(&rig).await;
    assert!(after < 30, "{after} s");
    assert_eq!(view.children[1].state, OperationChildState::Rejected);
    assert_eq!(
        view.children[1].error.as_ref().unwrap().code,
        InternalErrorCode::OwnerUnavailable
    );
    assert_eq!(rig.nodes.state.lock().children.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_of_one_node_sends_the_child_to_the_next_and_cancels_what_may_wait_there() {
    let to = || vec![key("n1", 1), key("n2", 2)];
    let (rig, _) = cell(vec![child(0, to()), child(1, to())], 2);
    publish_ready(&rig);
    let unsupported = refusal(InternalErrorCode::UnsupportedCombination);
    let failed = Err(CallError::refused(
        "m",
        503,
        InternalErrorCode::CapacityUnavailable,
        "the start failed",
    ));
    {
        let mut nodes = rig.nodes.state.lock();
        // Refused before anything happened, and failed after something may have.
        let slot = |n: u32| ("n1".to_owned(), n);
        nodes.materialize.insert(slot(0), vec![unsupported]);
        nodes.materialize.insert(slot(1), vec![failed]);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 2, "{view:?}");
    assert!(after <= 1, "both moved in one pass, not after {after} s");
    let nodes = rig.nodes.state.lock();
    assert_eq!(nodes.cancels.len(), 1);
    let (at, cancelled) = &nodes.cancels[0];
    let sent = |slot: u32| nodes.materialized.iter().find(|(_, r)| r.slot == slot);
    assert_eq!(
        (at.as_str(), cancelled),
        ("n1", &sent(1).unwrap().1.sandbox_id)
    );
}

#[tokio::test(start_paused = true)]
async fn the_parent_s_silence_before_the_seal_ends_every_child_at_its_deadline() {
    let (rig, _) = open_fork(vec![child(0, on(1)), child(1, on(2))], 2);
    rig.nodes.state.lock().silent.insert("n1".to_owned());
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert!((600..=606).contains(&after), "{after} s");
    assert_eq!(view.status, OperationStatus::Failed);
    for child in &view.children {
        assert_eq!(child.state, OperationChildState::Rejected);
        let error = child.error.as_ref().unwrap();
        assert_eq!(error.code, InternalErrorCode::AttemptExpired);
    }
}

#[tokio::test(start_paused = true)]
async fn a_parent_that_falls_silent_keeps_what_is_ready_and_is_owed_the_release() {
    // Two children start; two more never answer, one of them at a node that still speaks.
    let children = vec![
        child(0, on(1)),
        child(1, on(1)),
        child(2, on(1)),
        child(3, on(1)),
    ];
    let (rig, _) = cell(children, 1);
    for slot in [2, 3] {
        rig.nodes.state.lock().answers_lost.insert(slot, 1_000);
    }
    let worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(10)).await;
    rig.nodes.state.lock().silent.insert("n1".to_owned());
    let (view, after) = ended(&rig).await;
    assert!((600..=606).contains(&after), "{after} s");
    assert_eq!(view.status, OperationStatus::Completed);
    assert_eq!(ready(&view), 2);
    let kinds: Vec<_> = {
        let s = rig.store.state.lock();
        s.owed.iter().map(|n| (n.kind, n.subject.clone())).collect()
    };
    assert_eq!(kinds.len(), 3, "{kinds:?}");
    assert!(kinds.contains(&(NodeNoticeKind::ReleaseKeptCopy, "fork-ck".to_owned())));
    let cancels = kinds
        .iter()
        .filter(|(k, _)| *k == NodeNoticeKind::CancelForkChild);
    assert_eq!(cancels.count(), 2);
    drop(worker);
}

#[tokio::test(start_paused = true)]
async fn a_hundred_children_go_in_one_pass_eight_at_a_node() {
    let children = (0..100).map(|slot| child(slot, on(1))).collect();
    let (rig, _) = cell(children, 1);
    let takes = Duration::from_millis(40);
    for slot in 0..100 {
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 100);
    assert!(after <= 1, "{after} s");
    let nodes = rig.nodes.state.lock();
    assert_eq!(nodes.starting["n1"].1, NODE_CONCURRENCY);
    assert_eq!(nodes.materialized.len(), 100);
}

/// The writes of a fork follow its duration, not its children.
#[tokio::test(start_paused = true)]
async fn a_hundred_children_that_end_within_moments_take_a_handful_of_writes() {
    let children: Vec<_> = (0..100)
        .map(|slot| child(slot, on(1 + u128::from(slot % 4))))
        .collect();
    let (rig, _) = cell(children, 4);
    publish_ready(&rig);
    rig.store.state.lock().update_takes = Duration::from_millis(20);
    for slot in 0..100 {
        let takes = Duration::from_millis(u64::from(5 + slot % 9));
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, _) = ended(&rig).await;
    assert_eq!(ready(&view), 100);
    let s = rig.store.state.lock();
    let of_children = |u: &&OperationUpdateRequest| {
        u.phase == OperationPhase::Distributing && u.children.iter().any(|c| c.sandbox_id.is_some())
    };
    let writes = s.updates.iter().filter(of_children).count();
    assert!(writes <= 5, "{writes} writes");
}

#[tokio::test(start_paused = true)]
async fn a_store_that_fails_for_two_seconds_loses_no_child_and_aborts_no_call() {
    let children = (0..6).map(|slot| child(slot, on(1))).collect();
    let (rig, _) = cell(children, 1);
    for slot in 0..6 {
        let takes = Duration::from_millis(500 * u64::from(slot + 1));
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_millis(400)).await;
    rig.store
        .state
        .lock()
        .unavailable
        .insert("update_operation");
    tokio::time::sleep(Duration::from_secs(2)).await;
    rig.store.state.lock().unavailable.clear();
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 6);
    assert!(after <= 5, "{after} s");
    let sent = rig.nodes.state.lock().materialized.len();
    assert_eq!(sent, 6, "no child was sent twice");
}

#[tokio::test(start_paused = true)]
async fn one_child_that_hangs_holds_up_no_other() {
    let children = (0..40).map(|slot| child(slot, on(1))).collect();
    let (rig, _) = cell(children, 1);
    let hangs = Duration::from_secs(90);
    rig.nodes.state.lock().materialize_takes.insert(0, hangs);
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(ready(&rig.store.operation_view(id11())), 39, "recorded too");
    let (view, after) = ended(&rig).await;
    assert_eq!((ready(&view), after), (40, 90));
}

/// The hook of a parent may run as long as all of a child's time: the children have theirs from
/// the seal on.
#[tokio::test(start_paused = true)]
async fn the_time_of_the_children_counts_from_the_seal() {
    let rig = capturing(2, Some(Duration::from_secs(590)));
    for slot in 0..2 {
        let takes = Duration::from_secs(60);
        rig.nodes.state.lock().materialize_takes.insert(slot, takes);
    }
    let _worker = Passes::start(&rig, "w/1");
    let (view, after) = ended(&rig).await;
    assert_eq!(ready(&view), 2, "{view:?}");
    assert!((700..730).contains(&after), "{after} s");
    let sealed_at = view.artifact_progress.unwrap().sealed_at.unwrap();
    assert!(
        (T0 + 590_000..T0 + 600_000).contains(&sealed_at),
        "{sealed_at}"
    );
    assert_eq!(rig.nodes.state.lock().fork_sources.len(), 1, "asked once");
}

/// A capture that comes to no end ends its fork, and not only at the operation's last resort: so
/// it is with a node that says nothing.
#[tokio::test(start_paused = true)]
async fn a_parent_that_is_never_captured_ends_its_fork_in_time() {
    for silent in [false, true] {
        let rig = capturing(2, Some(Duration::from_secs(86_400)));
        if silent {
            rig.nodes.state.lock().silent.insert("n1".to_owned());
        }
        let _worker = Passes::start(&rig, "w/1");
        let (view, after) = ended(&rig).await;
        assert!((790..=800).contains(&after), "{after} s, silent: {silent}");
        assert_eq!(view.status, OperationStatus::Failed);
        for child in &view.children {
            assert_eq!(child.state, OperationChildState::Rejected);
            let error = child.error.as_ref().unwrap();
            assert_eq!(error.code, InternalErrorCode::AttemptExpired);
            assert!(error.message.contains("not captured"), "{}", error.message);
        }
        assert!(rig.nodes.state.lock().materialized.is_empty());
    }
}

/// A fork of `children` at `n1` that sends one child at a time, whose capture takes `takes` and is
/// waited for 790 s.
fn capturing(children: u32, takes: Option<Duration>) -> Rig {
    let rig = one_by_one(children);
    let mut store = rig.store.state.lock();
    let view = store.operations.get_mut(&id11()).unwrap();
    let plan = view.coordinator_plan.as_mut().unwrap();
    let source = plan.fork_source_request.as_mut().unwrap();
    source.not_after_ms = Some(T0 + 790_000);
    drop(store);
    let mut nodes = rig.nodes.state.lock();
    nodes.dispositions.clear();
    nodes.captures_take = takes;
    drop(nodes);
    rig
}

#[tokio::test(start_paused = true)]
async fn a_long_upload_past_the_child_deadline_writes_nothing() {
    let (rig, _) = cell(vec![child(0, on(1))], 1);
    publish_ready(&rig);
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Uploading,
        ..published()
    });
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(700)).await;
    let before = rig.store.state.lock().updates.len();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(rig.store.state.lock().updates.len(), before);
    // The upload never ends: the operation does, at its own deadline, with the child it has.
    let (view, after) = ended(&rig).await;
    assert!((2_400..=2_406).contains(&after), "{after} s");
    assert_eq!(view.status, OperationStatus::Completed);
    let progress = view.artifact_progress.unwrap();
    assert_eq!(progress.state, ArtifactProgressState::PublicationFailed);
}

#[tokio::test(start_paused = true)]
async fn a_snapshot_of_a_slow_capture_waits_for_it() {
    let (rig, view) = open_fork(Vec::new(), 1);
    // The node still captures.
    let source = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(500));
    let still = capture(false);
    rig.nodes.state.lock().dispositions.insert(source, still);
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_secs(30)).await;
    let open = rig.store.operation_view(view.operation_id);
    assert!(!crate::reconcile::terminal(open.status), "{open:?}");
    sealed_source(&rig);
    let (done, _) = ended(&rig).await;
    assert_eq!(done.status, OperationStatus::Completed);
}

#[tokio::test(start_paused = true)]
async fn a_fork_starts_its_children_within_moments_of_its_capture() {
    // Accepted after the worker started, and no round is due for five seconds.
    let (rig, view) = open_fork(vec![child(0, on(1))], 1);
    rig.store.state.lock().operations.clear();
    let _worker = Passes::start(&rig, "w/1");
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.nodes.state.lock().captures_take = Some(Duration::from_millis(200));
    rig.store.add_operation(view);
    let (done, _) = ended(&rig).await;
    assert_eq!(ready(&done), 1);
    let took = rig.clock.now_ms() - T0;
    assert!(took < 1_600, "{took} ms");
}

/// Every tenth answer of a materialize is lost, over forks of 32 children on four nodes.
#[tokio::test(start_paused = true)]
async fn forks_whose_answers_are_lost_complete_long_before_their_deadline() {
    let children: Vec<_> = (0..32)
        .map(|slot| child(slot, on(1 + u128::from(slot % 4))))
        .collect();
    for seed in 0..8_u32 {
        let (rig, _) = cell(children.clone(), 4);
        publish_ready(&rig);
        for slot in 0..32_u32 {
            let lost = usize::from((slot * 7 + seed * 13) % 10 == 0);
            rig.nodes.state.lock().answers_lost.insert(slot, lost);
        }
        let _worker = Passes::start(&rig, "w/1");
        let (view, after) = ended(&rig).await;
        assert_eq!(ready(&view), 32);
        assert!(after < 10, "{after} s");
        assert_eq!(rig.nodes.state.lock().children.len(), 32);
    }
}

/// The whole process, not the test's own loops: a fork that is accepted between two rounds starts
/// at the next look for new operations.
#[tokio::test(start_paused = true)]
async fn a_running_worker_starts_a_fork_between_its_rounds() {
    let (rig, view) = cell(vec![child(0, on(1))], 1);
    rig.store.state.lock().operations.clear();
    let worker = crate::worker::Worker::new(
        Arc::clone(&rig.ctx),
        agentrun_identity::ProcessEpoch::new_v7(),
    );
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(Arc::new(worker).run(async move {
        let _ = stopped.await;
    }));
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    rig.store.add_operation(view);
    let accepted = rig.clock.now_ms();
    let (view, _) = ended(&rig).await;
    assert_eq!(ready(&view), 1);
    let took = rig.clock.now_ms() - accepted;
    assert!(took < 2_000, "{took} ms");
    let _ = stop.send(());
    running.await.unwrap();
}
