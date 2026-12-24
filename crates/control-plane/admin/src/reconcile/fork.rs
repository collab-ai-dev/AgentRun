//! The fork coordinator. A pass captures the parent at its node (once, by the fork source's
//! operation), publishes the checkpoint when the fork asks it, and sends the children still owed
//! at once: at most `fork_child_concurrency`, one node in turn, checking the child deadline and
//! the lease before each, and writing what settled whenever the dispatch waits on a node.
//!
//! | Child event | Result |
//! |---|---|
//! | Ready | `ready` |
//! | Refused before admission (a retryable refusal) | The head of its candidates is spent; it takes another child ID on the next node, or is `rejected` with none left |
//! | Refused for good | `rejected` |
//! | Unknown outcome | Bound to its node (`indeterminate`) until the child deadline |
//! | Deadline, never sent | `rejected` with `attempt_expired` |
//! | Deadline, unknown | Cancelled at its node: ended is `rejected` (`attempt_cancelled`), ready counts as ready, no answer owes the cancel as a node notice |
//! | Publication failed | Every child not on the parent's node not yet sent is `rejected` with `publication_failed` |
//!
//! The fork completes when every child is settled and, with publication, the artifact is ready or
//! its publication failed. Without publication the checkpoint is released at the parent's node
//! first; a node that does not answer the release keeps the operation open.

use std::collections::BTreeMap;

use agentrun_identity::{InstanceId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, AuthorizedArtifactDescriptor, AuthorizedArtifactKind,
    InternalArtifactRecord, InternalError, InternalErrorCode, InternalOperationChild,
    InternalOperationView, NetworkPolicyBinding, NodeArtifactReleaseRequest,
    NodeCancelCreateOutcome, NodeCancelCreateRequest, NodeForkSourceSealed, NodeInstanceKey,
    NodeMaterializeOutcome, NodeMaterializeRequest, NodeMaterializeResult, NodeNetworkAuthority,
    NodeNetworkInput, NodeNoticeBatch, NodeNoticeKind, NodeNoticeRequest, NodeOperationDisposition,
    NodeRecord, NodeSandboxRecord, OperationChildState, OperationPhase, OperationStatus,
    PeerHolder, ReadyArtifactDescriptor, RequestedCompletion,
};
use tokio::task::JoinSet;

use crate::context::{Context, Ports};
use crate::error::{CallResult, MalformedSnafu, Result};
use crate::nodes::{NodeApi, NodeTarget};
use crate::reconcile::prepare::{Build, judge as judge_build};
use crate::reconcile::publication::{self, Published, seal_request};
use crate::reconcile::{Lease, call, fail_with, internal_error, milestone, untold_error};
use crate::registry::Registry;
use crate::store::StoreApi;

/// Where the fork's checkpoint can be read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Not sealed yet: nothing is sent.
    Waiting,
    /// Sealed at the parent's node: only its children are sent.
    ParentOnly,
    /// Published and ready: every child is sent.
    Everywhere,
    /// The publication failed: only the parent's node can serve.
    PublicationFailed,
}

/// Whether a child was never sent (or must take a new ID).
pub fn owed(child: &InternalOperationChild) -> bool {
    child.state == OperationChildState::Pending
        && child.sandbox_id.is_none()
        && !child.nodes.is_empty()
}

/// Whether a child's outcome is unknown: sent with no answer, or answered indeterminate.
pub fn unknown(child: &InternalOperationChild) -> bool {
    child.state == OperationChildState::Indeterminate
        || (child.state == OperationChildState::Pending && child.sandbox_id.is_some())
}

/// Whether a child's cancel has been owed to its node.
pub fn cancel_owed(child: &InternalOperationChild) -> bool {
    child.state == OperationChildState::Indeterminate
        && child
            .error
            .as_ref()
            .is_some_and(|e| e.code == InternalErrorCode::AttemptCancelled)
}

/// Whether a child is settled for the fork's completion.
pub fn settled(child: &InternalOperationChild) -> bool {
    matches!(
        child.state,
        OperationChildState::Ready | OperationChildState::Rejected
    ) || cancel_owed(child)
}

/// The slots to send now, in order: owed children whose head candidate the source can serve, at
/// most `concurrency`, one node in turn.
pub fn dispatch_order(
    children: &[InternalOperationChild],
    parent: &NodeInstanceKey,
    source: Source,
    concurrency: usize,
) -> Vec<u32> {
    let mut by_node: BTreeMap<(String, agentrun_identity::Uuid), Vec<u32>> = BTreeMap::new();
    for child in children.iter().filter(|c| owed(c)) {
        let Some(head) = child.nodes.first() else {
            continue;
        };
        let servable = match source {
            Source::Waiting => false,
            Source::ParentOnly | Source::PublicationFailed => head == parent,
            Source::Everywhere => true,
        };
        if servable {
            by_node
                .entry((head.node_id.clone(), head.instance_uid))
                .or_default()
                .push(child.slot);
        }
    }
    let mut queues: Vec<std::collections::VecDeque<u32>> =
        by_node.into_values().map(Into::into).collect();
    let mut order = Vec::new();
    while order.len() < concurrency && queues.iter().any(|q| !q.is_empty()) {
        for queue in &mut queues {
            if order.len() >= concurrency {
                break;
            }
            if let Some(slot) = queue.pop_front() {
                order.push(slot);
            }
        }
    }
    order
}

/// What a child's materialize answered.
#[derive(Clone, Debug, PartialEq)]
pub enum ChildOutcome {
    /// The child is ready.
    Ready,
    /// Refused before admission: try the next candidate.
    Refused(InternalError),
    /// Refused for good.
    Rejected(InternalError),
    /// No answer, or an indeterminate one.
    Unknown,
}

/// Classifies a materialize's answer.
pub fn classify(result: &CallResult<NodeMaterializeResult>) -> ChildOutcome {
    match result {
        Ok(r) => match r.outcome {
            NodeMaterializeOutcome::Ready => ChildOutcome::Ready,
            NodeMaterializeOutcome::Indeterminate => ChildOutcome::Unknown,
            NodeMaterializeOutcome::Rejected => {
                let error = r.error.clone().unwrap_or_else(|| {
                    internal_error(InternalErrorCode::CapacityUnavailable, "refused", true)
                });
                if error.retryable {
                    ChildOutcome::Refused(error)
                } else {
                    ChildOutcome::Rejected(error)
                }
            }
        },
        Err(e) if e.unknown() => ChildOutcome::Unknown,
        Err(e) => {
            let error = e
                .body()
                .cloned()
                .unwrap_or_else(|| untold_error(InternalErrorCode::Internal, e.to_string(), false));
            if error.retryable {
                ChildOutcome::Refused(error)
            } else {
                ChildOutcome::Rejected(error)
            }
        }
    }
}

/// Applies a child's outcome.
pub fn apply(child: &mut InternalOperationChild, outcome: ChildOutcome) {
    match outcome {
        ChildOutcome::Ready => {
            child.state = OperationChildState::Ready;
            child.error = None;
        }
        ChildOutcome::Refused(error) => {
            if !child.nodes.is_empty() {
                child.nodes.remove(0);
            }
            child.sandbox_id = None;
            child.node_operation_id = None;
            if child.nodes.is_empty() {
                child.state = OperationChildState::Rejected;
                child.error = Some(error);
            }
        }
        ChildOutcome::Rejected(error) => {
            child.state = OperationChildState::Rejected;
            child.error = Some(error);
        }
        ChildOutcome::Unknown => child.state = OperationChildState::Indeterminate,
    }
}

/// Rejects every owed child the source can no longer serve: with the publication failed, those
/// not headed to the parent's node.
pub fn reject_unservable(
    children: &mut [InternalOperationChild],
    parent: &NodeInstanceKey,
    source: Source,
) -> bool {
    let mut changed = false;
    if source != Source::PublicationFailed {
        return false;
    }
    for child in children.iter_mut().filter(|c| owed(c)) {
        if child.nodes.first() != Some(parent) {
            child.state = OperationChildState::Rejected;
            child.error = Some(internal_error(
                InternalErrorCode::PublicationFailed,
                "the fork's checkpoint was not published",
                false,
            ));
            changed = true;
        }
    }
    changed
}

/// The children past the child deadline: owed ones are rejected `attempt_expired`; the slots of
/// unknown ones, whose cancel the pass sends, are answered.
pub fn expire(children: &mut [InternalOperationChild]) -> Vec<u32> {
    let mut cancels = Vec::new();
    for child in children.iter_mut() {
        if child.state == OperationChildState::Pending && child.sandbox_id.is_none() {
            child.state = OperationChildState::Rejected;
            child.error = Some(internal_error(
                InternalErrorCode::AttemptExpired,
                "the fork's child deadline passed",
                false,
            ));
        } else if unknown(child) && !cancel_owed(child) {
            cancels.push(child.slot);
        }
    }
    cancels
}

/// How a fork ends, once every child settled.
pub fn completion(children: &[InternalOperationChild]) -> (OperationStatus, Option<InternalError>) {
    if children
        .iter()
        .any(|c| c.state == OperationChildState::Ready)
    {
        return (OperationStatus::Completed, None);
    }
    let error = children
        .iter()
        .find_map(|c| c.error.clone())
        .unwrap_or_else(|| {
            internal_error(
                InternalErrorCode::CapacityUnavailable,
                "no child of the fork started",
                true,
            )
        });
    (OperationStatus::Failed, Some(error))
}

/// How a fork of no children (a snapshot) ends: completed once its checkpoint is sealed and,
/// where it publishes, ready; failed with the fork source's own error, or `publication_failed`.
pub fn snapshot_completion(
    progress: Option<ArtifactProgressState>,
    publish: bool,
    source_error: Option<InternalError>,
) -> (OperationStatus, Option<InternalError>) {
    if let Some(error) = source_error {
        return (OperationStatus::Failed, Some(error));
    }
    match progress {
        Some(ArtifactProgressState::Ready) => (OperationStatus::Completed, None),
        Some(ArtifactProgressState::Sealed | ArtifactProgressState::Publishing) if !publish => {
            (OperationStatus::Completed, None)
        }
        Some(ArtifactProgressState::PublicationFailed) => (
            OperationStatus::Failed,
            Some(internal_error(
                InternalErrorCode::PublicationFailed,
                "the snapshot's checkpoint was not published",
                true,
            )),
        ),
        _ => (
            OperationStatus::Failed,
            Some(internal_error(
                InternalErrorCode::Internal,
                "the snapshot's checkpoint was not sealed",
                true,
            )),
        ),
    }
}

/// The network a child starts under: the parent's, with its inline policy, under the tenant's
/// epoch and ceiling as the fork read them. The parent's own are as old as the parent, and a
/// child that took them would carry a ceiling the operator has tightened since.
pub fn child_network(
    parent: &NodeSandboxRecord,
    sealed: &NodeForkSourceSealed,
    authority: &NodeNetworkAuthority,
) -> NodeNetworkInput {
    let n = &parent.effective_network;
    NodeNetworkInput {
        egress_mode: n.egress_mode,
        required_capabilities: n.required_capabilities.clone(),
        adapter_profile_version: n.adapter_profile_version,
        inspection: n.inspection,
        policy: NetworkPolicyBinding {
            mandatory_epoch: authority.mandatory_epoch,
            ceiling: authority.ceiling.clone(),
            ..n.policy.clone()
        },
        inline: n
            .policy
            .inline_digest
            .as_ref()
            .and(sealed.network_policy_content.clone()),
        dns: n.dns.clone(),
    }
}

/// The ready descriptor children on other nodes restore from: the readied artifact, read from
/// its durable location, with the parent's node as a holder.
pub fn ready_descriptor(
    record: &InternalArtifactRecord,
    holder: Option<PeerHolder>,
) -> Option<ReadyArtifactDescriptor> {
    Some(ReadyArtifactDescriptor {
        artifact_id: record.artifact_id.clone(),
        kind: record.kind,
        manifest_digest: record.manifest_digest.clone()?,
        tenant_id: record.tenant_id.clone(),
        compatibility_fingerprint: record.compatibility_fingerprint.clone()?,
        cpu_template: record.cpu_template.clone()?,
        restore_format: record.restore_format.clone()?,
        agent_wire: record.agent_wire.clone()?,
        memory_base: record.memory_base.clone(),
        boot_fingerprint: record.boot_fingerprint.clone()?,
        vcpus: record.vcpus,
        mem_mib: record.mem_mib,
        disk_mib: record.disk_mib,
        ready_revision: record.ready_revision?,
        object_url: record.durable_locations.first()?.clone(),
        object_access_expires_at: 0,
        memory_chain: record.memory_chain.clone(),
        rootfs_chain: record.rootfs_chain.clone(),
        holders: holder.map(|h| vec![h]),
    })
}

/// A fork child's ID on a candidate.
pub fn child_id(
    view: &InternalOperationView,
    accepted_at_ms: u64,
    slot: u32,
    target: &NodeRecord,
) -> Option<String> {
    let tenant = TenantId::parse(&view.tenant_id).ok()?;
    let tag = NodeTag::parse(&target.node_tag).ok()?;
    Some(
        SandboxId::fork_child(
            tenant,
            OperationId::from_uuid(view.operation_id),
            accepted_at_ms,
            slot,
            InstanceId::from_uuid(target.instance.instance_uid),
            tag,
        )
        .to_string(),
    )
}

struct Sources {
    parent: NodeSandboxRecord,
    sealed: NodeForkSourceSealed,
    ready: Option<ReadyArtifactDescriptor>,
}

#[allow(clippy::too_many_arguments)]
fn materialize_request(
    view: &InternalOperationView,
    child: &InternalOperationChild,
    sandbox_id: String,
    expected: NodeInstanceKey,
    parent_node: &NodeInstanceKey,
    sources: &Sources,
) -> Option<NodeMaterializeRequest> {
    let source = if &expected == parent_node {
        AuthorizedArtifactDescriptor {
            kind: AuthorizedArtifactKind::Sealed,
            sealed: Some(sources.sealed.artifact.clone()),
            committed: None,
            ready: None,
            held: None,
        }
    } else {
        AuthorizedArtifactDescriptor {
            kind: AuthorizedArtifactKind::Ready,
            sealed: None,
            committed: None,
            ready: Some(sources.ready.clone()?),
            held: None,
        }
    };
    let parent = &sources.parent;
    let plan = view.coordinator_plan.as_ref()?;
    let authority = plan.fork_network_authority.as_ref()?;
    Some(NodeMaterializeRequest {
        request_id: agentrun_identity::Uuid::now_v7(),
        expected_instance: expected,
        operation_id: view.operation_id,
        operation_digest: view.request_digest.clone(),
        slot: child.slot,
        sandbox_id,
        tenant_id: view.tenant_id.clone(),
        source,
        virt: plan.fork_virt?,
        resources: parent.resources.clone(),
        class: parent.class,
        limits: parent.limits.clone(),
        effective_lifecycle: parent.effective_lifecycle.clone(),
        network: child_network(parent, &sources.sealed, authority),
        labels: child
            .labels
            .clone()
            .unwrap_or_else(|| parent.labels.clone()),
        remote_memory: child.remote_memory.clone(),
        rootfs: child.rootfs.clone(),
        archive_target: child.archive_target,
        replica_period_secs: child.replica_period_secs,
    })
}

fn source_failed(d: &NodeOperationDisposition) -> Option<InternalError> {
    match judge_build(d) {
        Build::Failed(e) => Some(e),
        _ => None,
    }
}

/// Drives one fork as far as it goes now.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<()> {
    let plan = view.coordinator_plan.clone();
    let (Some(parent_node), Some(fork_source), Some(parent_id)) = (
        plan.as_ref().and_then(|p| p.source_node.clone()),
        plan.as_ref().and_then(|p| p.fork_source_request.clone()),
        view.sandbox_id.clone(),
    ) else {
        return MalformedSnafu {
            what: "a fork",
            reason: "the plan names no parent node or fork source".to_owned(),
        }
        .fail();
    };
    if !view.children.is_empty()
        && plan
            .as_ref()
            .is_none_or(|p| p.fork_network_authority.is_none() || p.fork_virt.is_none())
    {
        // The parent's own epoch and ceiling are no stand-in, nor is its node's kind: nothing
        // starts under them.
        let error = internal_error(
            InternalErrorCode::InvalidRequest,
            "the fork's plan names no network authority or no kind of node",
            false,
        );
        return fail_with(&ctx.store, lease, &view, error).await.map(|_| ());
    }
    let accepted_at = plan.as_ref().map_or(0, |p| p.accepted_at);
    let deadline_ms = i64::try_from(accepted_at)
        .unwrap_or(i64::MAX)
        .saturating_add(
            i64::try_from(ctx.settings.fork_child_deadline.as_millis()).unwrap_or(i64::MAX),
        );
    let publish =
        view.requested_completion == RequestedCompletion::ChildrenTerminalAndArtifactReady;
    let mut view = view;

    // The fork source: captured once at the parent's node.
    let parent_target = registry.target(&parent_node);
    let mut sources = None;
    let mut source = Source::Waiting;
    let mut source_error = None;
    if let Some(target) = &parent_target {
        let operation = fork_source.mutation.operation_id;
        match ctx.nodes.disposition(target, operation).await {
            Err(e) if e.is(InternalErrorCode::NotFound) => {
                lease.check()?;
                ctx.nodes
                    .fork_source(target, &parent_id, &fork_source)
                    .await
                    .map_err(call("capture a fork source"))?;
                if view.phase == OperationPhase::Validating {
                    milestone(&ctx.store, lease, &view, |u| {
                        u.status = OperationStatus::Running;
                        u.phase = OperationPhase::Checkpointing;
                    })
                    .await?;
                }
                return Ok(());
            }
            Err(_) => return Ok(()),
            Ok(d) => {
                if let Some(error) = source_failed(&d) {
                    for child in view.children.iter_mut().filter(|c| owed(c)) {
                        child.state = OperationChildState::Rejected;
                        child.error = Some(error.clone());
                    }
                    source_error = Some(error);
                } else if let (Some(sealed), Some(parent)) = (d.fork_source_sealed, d.sandbox) {
                    sources = Some(Sources {
                        parent,
                        sealed,
                        ready: None,
                    });
                    source = Source::ParentOnly;
                }
            }
        }
    }

    // The checkpoint's seal and, when asked, its publication.
    if let (Some(s), Some(target)) = (sources.as_mut(), &parent_target) {
        let progress = view.artifact_progress.as_ref().map(|p| p.state);
        if progress.is_none() || progress == Some(ArtifactProgressState::Building) {
            lease.check()?;
            if let Err(e) = ctx
                .store
                .seal_artifact(&fork_source.artifact_id, &seal_request(&s.sealed.artifact))
                .await
                && !e.is(InternalErrorCode::LifecycleConflict)
            {
                return Err(call("seal a fork source")(e));
            }
            view = milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Running;
                u.phase = OperationPhase::Distributing;
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::Sealed,
                    manifest_digest: None,
                    ready_revision: None,
                    error: None,
                });
            })
            .await?;
        }
        if publish {
            let progress = view.artifact_progress.as_ref().map(|p| p.state);
            if progress == Some(ArtifactProgressState::PublicationFailed) {
                source = Source::PublicationFailed;
            } else {
                match publication::drive(ctx, lease, target, &fork_source.artifact_id).await? {
                    Published::Ready(record, holder) => {
                        s.ready = ready_descriptor(&record, holder);
                        source = Source::Everywhere;
                        if progress != Some(ArtifactProgressState::Ready) {
                            view = milestone(&ctx.store, lease, &view, |u| {
                                u.artifact_progress = Some(ArtifactProgress {
                                    state: ArtifactProgressState::Ready,
                                    manifest_digest: record.manifest_digest.clone(),
                                    ready_revision: record.ready_revision,
                                    error: None,
                                });
                            })
                            .await?;
                        }
                    }
                    Published::Failed(reason) => {
                        source = Source::PublicationFailed;
                        view = milestone(&ctx.store, lease, &view, |u| {
                            u.artifact_progress = Some(ArtifactProgress {
                                state: ArtifactProgressState::PublicationFailed,
                                manifest_digest: None,
                                ready_revision: None,
                                error: Some(reason),
                            });
                        })
                        .await?;
                    }
                    Published::Waiting(_) => {}
                }
            }
        }
    }

    let mut changed = reject_unservable(&mut view.children, &parent_node, source);
    if parent_target.is_none() {
        // The parent's node left the cell: nothing will capture it.
        for child in view.children.iter_mut().filter(|c| owed(c)) {
            child.state = OperationChildState::Rejected;
            child.error = Some(internal_error(
                InternalErrorCode::OwnerUnavailable,
                "the parent's node is no longer admitted",
                true,
            ));
            changed = true;
        }
    }

    // The child deadline.
    if ctx.now_ms() >= deadline_ms {
        let cancels = expire(&mut view.children);
        changed = true;
        let mut owe = Vec::new();
        for slot in cancels {
            let Some(child) = view.children.iter_mut().find(|c| c.slot == slot) else {
                continue;
            };
            let (Some(sandbox_id), Some(node)) =
                (child.sandbox_id.clone(), child.nodes.first().cloned())
            else {
                continue;
            };
            let answer = match registry.target(&node) {
                Some(t) => Some(
                    ctx.nodes
                        .cancel_create(
                            &t,
                            &sandbox_id,
                            &NodeCancelCreateRequest {
                                instance_uid: node.instance_uid,
                            },
                        )
                        .await,
                ),
                None => None,
            };
            match answer {
                Some(Ok(a)) if a.outcome == NodeCancelCreateOutcome::Ready => {
                    child.state = OperationChildState::Ready;
                    child.error = None;
                }
                Some(Ok(_)) => {
                    child.state = OperationChildState::Rejected;
                    child.error = Some(internal_error(
                        InternalErrorCode::AttemptCancelled,
                        "the child was cancelled at its deadline",
                        false,
                    ));
                }
                _ => {
                    owe.push(NodeNoticeRequest {
                        kind: NodeNoticeKind::CancelForkChild,
                        subject: sandbox_id,
                        node_id: node.node_id.clone(),
                        instance_uid: Some(node.instance_uid),
                        tenant_id: view.tenant_id.clone(),
                    });
                    child.state = OperationChildState::Indeterminate;
                    child.error = Some(internal_error(
                        InternalErrorCode::AttemptCancelled,
                        "the child's cancel is owed to its node",
                        false,
                    ));
                }
            }
        }
        if !owe.is_empty() {
            lease.check()?;
            ctx.store
                .owe_notices(&NodeNoticeBatch { notices: owe })
                .await
                .map_err(call("owe a child's cancel"))?;
        }
    }
    if changed {
        view = milestone(&ctx.store, lease, &view, |_| {}).await?;
    }

    // The children still owed.
    if let Some(sources) = &sources
        && ctx.now_ms() < deadline_ms
    {
        view = dispatch(
            ctx,
            registry,
            lease,
            view,
            &parent_node,
            source,
            accepted_at,
            sources,
        )
        .await?;
    }

    // Completion.
    let artifact_done = !publish
        || matches!(
            view.artifact_progress.as_ref().map(|p| p.state),
            Some(ArtifactProgressState::Ready | ArtifactProgressState::PublicationFailed)
        )
        || sources.is_none();
    if !view.children.iter().all(settled) || !artifact_done {
        return Ok(());
    }
    if !publish && sources.is_some() {
        let Some(target) = &parent_target else {
            return Ok(());
        };
        let request = NodeArtifactReleaseRequest {
            tenant_id: view.tenant_id.clone(),
        };
        if ctx
            .nodes
            .release_artifact(target, &fork_source.artifact_id, &request)
            .await
            .is_err()
        {
            return Ok(());
        }
    }
    let (status, error) = if view.children.is_empty() {
        snapshot_completion(
            view.artifact_progress.as_ref().map(|p| p.state),
            publish,
            source_error,
        )
    } else {
        completion(&view.children)
    };
    milestone(&ctx.store, lease, &view, |u| {
        u.status = status;
        u.phase = OperationPhase::Finalizing;
        u.error = error;
    })
    .await
    .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
async fn dispatch<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    mut view: InternalOperationView,
    parent_node: &NodeInstanceKey,
    source: Source,
    accepted_at: u64,
    sources: &Sources,
) -> Result<InternalOperationView> {
    let order = dispatch_order(
        &view.children,
        parent_node,
        source,
        ctx.settings.fork_child_concurrency,
    );
    let mut calls = JoinSet::new();
    for slot in order {
        lease.check()?;
        let Some(index) = view.children.iter().position(|c| c.slot == slot) else {
            continue;
        };
        let child = &view.children[index];
        let Some(head) = child.nodes.first().cloned() else {
            continue;
        };
        let record = registry.get(&head).filter(|r| r.admitted).cloned();
        let request = record.as_ref().and_then(|r| {
            let id = child_id(&view, accepted_at, slot, r)?;
            materialize_request(&view, child, id, head.clone(), parent_node, sources)
        });
        let (Some(record), Some(request)) = (record, request) else {
            // A candidate that left the cell refuses before admission.
            let refusal = internal_error(
                InternalErrorCode::CapacityUnavailable,
                "the candidate is no longer admitted",
                true,
            );
            apply(&mut view.children[index], ChildOutcome::Refused(refusal));
            continue;
        };
        view.children[index].sandbox_id = Some(request.sandbox_id.clone());
        view.children[index].node_operation_id = Some(view.operation_id);
        let nodes = ctx.nodes.clone();
        let target = NodeTarget::of(&record);
        calls.spawn(async move {
            let result = nodes.materialize(&target, &request).await;
            (slot, result)
        });
    }
    while let Some(joined) = calls.join_next().await {
        let Ok((slot, result)) = joined else {
            continue;
        };
        if let Some(child) = view.children.iter_mut().find(|c| c.slot == slot) {
            apply(child, classify(&result));
        }
        view = milestone(&ctx.store, lease, &view, |_| {}).await?;
    }
    Ok(view)
}

#[cfg(test)]
#[path = "fork.test.rs"]
mod tests;
