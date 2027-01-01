//! The fork coordinator. A pass captures the parent at its node (once, by the fork source's
//! operation), publishes the checkpoint when the fork asks it, and sends the children whose
//! outcome it does not know: at most `fork_child_concurrency` at once, at most
//! [`NODE_CONCURRENCY`] of them to one node, the next one as soon as one ends. What settled is
//! written in one write at a time, which takes along what settled while the last one ran.
//!
//! | Child event | Result |
//! |---|---|
//! | Ready | `ready` |
//! | Refused, and another node may take it | The head of its candidates is spent; it takes another child ID on the next node, or is `rejected` with none left |
//! | Refused for good | `rejected` |
//! | Unknown outcome | Bound to its node (`indeterminate`) and asked again there under the same ID, which the node answers with the first result |
//! | Its node left the cell, never sent | The next candidate, in the same pass |
//! | Its node left the cell, sent | `rejected` with `owner_unavailable`: its guests are gone with it |
//! | Child deadline, never sent | `rejected` with `attempt_expired` |
//! | Child deadline, unknown | Cancelled at its node: ended is `rejected` (`attempt_cancelled`), ready counts as ready, no answer owes the cancel as a node notice |
//! | Publication failed | Every child not yet sent goes to the parent's node where that is one of its candidates, else it is `rejected` with `publication_failed` |
//!
//! A child that may wait at its node is cancelled there before it moves, and none is sent to a node
//! before the operation's record names it there: a worker that takes the fork over asks that node,
//! and no other. So no slot gets two.
//!
//! The deadlines hold whatever the parent's node answers. The fork completes when every child is
//! settled and, with publication, the artifact is ready, its publication failed or the
//! operation's deadline passed. Without publication the checkpoint is released at the parent's
//! node; where that does not answer, the release is owed to it as a node notice.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use agentrun_identity::{InstanceId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, AuthorizedArtifactDescriptor, AuthorizedArtifactKind,
    InternalArtifactRecord, InternalError, InternalErrorCode, InternalOperationChild,
    InternalOperationView, NetworkPolicyBinding, NodeArtifactReleaseRequest,
    NodeCancelCreateOutcome, NodeCancelCreateRequest, NodeForkSourceRequest, NodeForkSourceSealed,
    NodeInstanceKey, NodeMaterializeOutcome, NodeMaterializeRequest, NodeMaterializeResult,
    NodeNetworkAuthority, NodeNetworkInput, NodeNoticeBatch, NodeNoticeKind, NodeNoticeRequest,
    NodeOperationDisposition, NodeRecord, NodeSandboxRecord, OperationChildState, OperationPhase,
    OperationStatus, PeerHolder, ReadyArtifactDescriptor, RequestedCompletion,
};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::context::{Context, Ports};
use crate::error::{CallResult, MalformedSnafu, Result};
use crate::facts::NodeIdentity;
use crate::join::join_limited;
use crate::nodes::{NodeApi, NodeTarget};
use crate::reconcile::prepare::{Build, judge as judge_build};
use crate::reconcile::publication::{self, Published};
use crate::reconcile::{
    Lease, Outcome, call, deadline_error, fail_with, internal_error, milestone, past_deadline,
    untold_error, update_of,
};
use crate::registry::Registry;
use crate::store::StoreApi;

/// Children of one fork sent to one node at once at most: one fork leaves room at a node's
/// restore gate for other starts.
pub const NODE_CONCURRENCY: usize = 8;

/// Children cancelled at once at the child deadline.
pub const CANCEL_CONCURRENCY: usize = 16;

/// How often a pass asks for the capture that it just asked for, before it leaves the rest to
/// the next pass: a capture is short, and the children wait for it.
const CAPTURE_POLLS: usize = 10;

/// The first wait between two such questions; it doubles up to [`CAPTURE_POLL_MAX`].
const CAPTURE_POLL_FIRST: Duration = Duration::from_millis(20);

/// The longest wait between two such questions.
const CAPTURE_POLL_MAX: Duration = Duration::from_millis(250);

/// The waits before a child with an unknown outcome is asked for again; the last one repeats.
const ASK_AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];

/// The first wait after a write that the store did not answer; it doubles up to
/// [`WRITE_AGAIN_MAX`].
const WRITE_AGAIN_FIRST: Duration = Duration::from_millis(100);

/// The longest such wait.
const WRITE_AGAIN_MAX: Duration = Duration::from_secs(2);

/// How often a pass that waits for its children looks whether the checkpoint is published.
const PUBLICATION_PERIOD: Duration = Duration::from_secs(1);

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

/// Whether the node that is next for `child` can read the checkpoint from `source`.
fn servable(child: &InternalOperationChild, parent: &NodeInstanceKey, source: Source) -> bool {
    child.nodes.first().is_some_and(|head| match source {
        Source::Waiting => false,
        Source::ParentOnly | Source::PublicationFailed => head == parent,
        Source::Everywhere => true,
    })
}

/// The child to send next: named at its node, its outcome unknown and not `held` back, with a head
/// candidate that the source can serve and that `calls` leaves under [`NODE_CONCURRENCY`]; the one
/// whose node has the fewest, then the lowest slot.
pub fn next_to_send(
    children: &[InternalOperationChild],
    parent: &NodeInstanceKey,
    source: Source,
    calls: &BTreeMap<NodeIdentity, usize>,
    held: impl Fn(u32) -> bool,
) -> Option<u32> {
    let mut best: Option<(usize, u32)> = None;
    for child in children {
        let open = unknown(child) && !cancel_owed(child);
        if !open || held(child.slot) || !servable(child, parent, source) {
            continue;
        }
        let Some(head) = child.nodes.first() else {
            continue;
        };
        let running = calls.get(&NodeIdentity::of_key(head)).copied();
        let place = (running.unwrap_or(0), child.slot);
        if place.0 < NODE_CONCURRENCY && best.is_none_or(|best| place < best) {
            best = Some(place);
        }
    }
    best.map(|(_, slot)| slot)
}

/// What a child's materialize answered.
#[derive(Clone, Debug, PartialEq)]
pub enum ChildOutcome {
    /// The child is ready.
    Ready,
    /// Refused where it was sent: try the next candidate.
    Refused(InternalError),
    /// Refused for good.
    Rejected(InternalError),
    /// No answer, or one that does not say what happened, by these words: ask the same node again.
    Unknown(String),
}

/// What follows a refusal of a child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterRefusal {
    /// The refusal is this node's: another one may take the child.
    NextCandidate,
    /// The node works on the child, or cannot say what became of it.
    SameNodeLater,
    /// No node will take it.
    EndChild,
}

/// What follows a refusal with `code`.
pub fn after_refusal(code: InternalErrorCode) -> AfterRefusal {
    use InternalErrorCode as C;
    match code {
        // No room, no class, no copy, no token that this node takes: nothing the next node shares.
        C::CapacityUnavailable
        | C::UnsupportedCombination
        | C::ArtifactUnavailable
        | C::PublicationFailed
        | C::SnapshotNotReady
        | C::SnapshotNotRestorable
        | C::NotFound
        | C::NotHere
        | C::Unauthenticated
        | C::Forbidden
        | C::NodeRegistrationRequired
        | C::NodeTagConflict
        | C::NodeTagTaken
        | C::RevisionGap
        | C::NoWarm
        | C::StockHeld
        | C::WarmCeiling
        | C::WarmNotReady => AfterRefusal::NextCandidate,
        // Only an earlier send of the same child can hold its ID, so a conflict is that one under
        // way; and what failed without a word may have started.
        C::LifecycleConflict
        | C::OwnerUnavailable
        | C::Restoring
        | C::CreateOutcomeAmbiguous
        | C::OperationOutcomeAmbiguous
        | C::Internal => AfterRefusal::SameNodeLater,
        C::InvalidRequest
        | C::QuotaExceeded
        | C::AuthEpochConflict
        | C::AttemptCancelled
        | C::AttemptExpired
        | C::Gone
        | C::IdempotencyConflict
        | C::OperationSuperseded
        | C::AnchorSuperseded
        | C::NotCapturable
        | C::SandboxNotReady
        | C::ExplicitResumeRequired => AfterRefusal::EndChild,
    }
}

/// Classifies a materialize's answer.
pub fn classify(result: &CallResult<NodeMaterializeResult>) -> ChildOutcome {
    let error = match result {
        Ok(answer) => match answer.outcome {
            NodeMaterializeOutcome::Ready => return ChildOutcome::Ready,
            NodeMaterializeOutcome::Indeterminate => {
                return ChildOutcome::Unknown("it cannot tell".to_owned());
            }
            NodeMaterializeOutcome::Rejected => answer.error.clone().unwrap_or_else(|| {
                internal_error(InternalErrorCode::CapacityUnavailable, "refused", true)
            }),
        },
        // An answer that is not a structured refusal says nothing about the child.
        Err(error) => match error.body() {
            Some(body) => body.clone(),
            None => return ChildOutcome::Unknown(error.to_string()),
        },
    };
    match after_refusal(error.code) {
        AfterRefusal::NextCandidate => ChildOutcome::Refused(error),
        AfterRefusal::SameNodeLater => {
            ChildOutcome::Unknown(format!("{}: {}", error.code, error.message))
        }
        AfterRefusal::EndChild => ChildOutcome::Rejected(error),
    }
}

/// Asks `target` for a child. A refusal ends the child there only where nothing of it can still
/// run: one that was sent before, or that failed instead of being refused, is cancelled first.
async fn ask<N: NodeApi>(
    nodes: &N,
    target: &NodeTarget,
    request: &NodeMaterializeRequest,
    sent_before: bool,
) -> ChildOutcome {
    let result = nodes.materialize(target, request).await;
    let outcome = classify(&result);
    let refused = matches!(
        outcome,
        ChildOutcome::Refused(_) | ChildOutcome::Rejected(_)
    );
    if !refused || !(sent_before || result.is_err()) {
        return outcome;
    }
    let cancel = NodeCancelCreateRequest {
        instance_uid: target.instance_uid,
    };
    let sandbox = &request.sandbox_id;
    match nodes.cancel_create(target, sandbox, &cancel).await {
        Ok(answer) => match answer.outcome {
            NodeCancelCreateOutcome::Ready => ChildOutcome::Ready,
            NodeCancelCreateOutcome::Ended => outcome,
        },
        Err(error) => ChildOutcome::Unknown(error.to_string()),
    }
}

/// Applies a child's outcome; answers whether it changed the child.
pub fn apply(child: &mut InternalOperationChild, outcome: ChildOutcome) -> bool {
    match outcome {
        ChildOutcome::Ready => {
            child.state = OperationChildState::Ready;
            child.error = None;
        }
        ChildOutcome::Refused(error) => {
            if !child.nodes.is_empty() {
                child.nodes.remove(0);
            }
            child.state = OperationChildState::Pending;
            child.error = None;
            child.sandbox_id = None;
            child.node_operation_id = None;
            if child.nodes.is_empty() {
                reject(child, error);
            }
        }
        ChildOutcome::Rejected(error) => reject(child, error),
        ChildOutcome::Unknown(cause) => {
            if child.state == OperationChildState::Indeterminate {
                return false;
            }
            child.state = OperationChildState::Indeterminate;
            child.error = child.nodes.first().map(|node| {
                let (id, instance) = (&node.node_id, node.instance_uid);
                let words = format!(
                    "node {id} (instance {instance}) did not say what became of it: {cause}"
                );
                untold_error(InternalErrorCode::OperationOutcomeAmbiguous, words, true)
            });
        }
    }
    true
}

fn reject(child: &mut InternalOperationChild, error: InternalError) {
    child.state = OperationChildState::Rejected;
    child.error = Some(error);
}

/// Follows what the registry says of the children's nodes; answers whether a child changed. A
/// child that was never sent goes on to its first candidate that is still in the cell; one that
/// was sent to a withdrawn incarnation went with it. A node that is only silent keeps its child.
pub fn follow_registry(children: &mut [InternalOperationChild], registry: &Registry) -> bool {
    let mut changed = false;
    for child in children.iter_mut() {
        if owed(child) {
            let planned = child.nodes.len();
            let left = child.nodes.iter().take_while(|n| !registry.admitted(n));
            let left = left.count();
            child.nodes.drain(..left);
            changed |= left > 0;
            if child.nodes.is_empty() {
                let words = format!("all {planned} nodes that could take the child left the cell");
                let error = InternalError {
                    public_detail: Some(words.clone()),
                    ..untold_error(InternalErrorCode::OwnerUnavailable, words, true)
                };
                reject(child, error);
            }
        } else if unknown(child)
            && !cancel_owed(child)
            && child.nodes.first().is_some_and(|n| registry.withdrawn(n))
        {
            let error = internal_error(
                InternalErrorCode::OwnerUnavailable,
                "the child's node left the cell",
                true,
            );
            reject(child, error);
            changed = true;
        }
    }
    changed
}

/// With the publication failed only the parent's node can serve: every owed child that has it
/// among its candidates goes there, and the others are rejected. Answers whether a child changed.
pub fn settle_unpublished(
    children: &mut [InternalOperationChild],
    parent: &NodeInstanceKey,
) -> bool {
    let mut changed = false;
    for child in children.iter_mut().filter(|c| owed(c)) {
        if child.nodes == std::slice::from_ref(parent) {
            continue;
        }
        changed = true;
        if child.nodes.contains(parent) {
            child.nodes = vec![parent.clone()];
        } else {
            let error = internal_error(
                InternalErrorCode::PublicationFailed,
                "the fork's checkpoint was not published",
                false,
            );
            reject(child, error);
        }
    }
    changed
}

/// Rejects every owed child with `error`; answers whether there was one.
fn reject_owed(children: &mut [InternalOperationChild], error: &InternalError) -> bool {
    let mut changed = false;
    for child in children.iter_mut().filter(|c| owed(c)) {
        reject(child, error.clone());
        changed = true;
    }
    changed
}

/// The slots of the unknown children whose cancel nobody owes yet.
pub fn to_cancel(children: &[InternalOperationChild]) -> Vec<u32> {
    let unknown = children.iter().filter(|c| unknown(c) && !cancel_owed(c));
    unknown.map(|c| c.slot).collect()
}

fn cancel_notice(
    view: &InternalOperationView,
    child: &InternalOperationChild,
) -> Option<NodeNoticeRequest> {
    let node = child.nodes.first()?;
    Some(NodeNoticeRequest {
        kind: NodeNoticeKind::CancelForkChild,
        subject: child.sandbox_id.clone()?,
        node_id: node.node_id.clone(),
        instance_uid: Some(node.instance_uid),
        tenant_id: view.tenant_id.clone(),
    })
}

/// The release of the fork's checkpoint at the parent's node, as a notice.
fn release_notice(view: &InternalOperationView) -> Option<NodeNoticeRequest> {
    let plan = view.coordinator_plan.as_ref()?;
    Some(NodeNoticeRequest {
        kind: NodeNoticeKind::ReleaseKeptCopy,
        subject: plan.fork_source_request.as_ref()?.artifact_id.clone(),
        node_id: plan.source_node.as_ref()?.node_id.clone(),
        instance_uid: None,
        tenant_id: view.tenant_id.clone(),
    })
}

fn publishes(view: &InternalOperationView) -> bool {
    view.requested_completion == RequestedCompletion::ChildrenTerminalAndArtifactReady
}

/// What a fork that ends without its coordinator still owes its nodes: the cancel of each child
/// with an unknown outcome, and the release of a checkpoint that nobody published.
pub fn owed_at_the_end(view: &InternalOperationView) -> Vec<NodeNoticeRequest> {
    let cancels = to_cancel(&view.children);
    let children = view.children.iter().filter(|c| cancels.contains(&c.slot));
    let mut notices: Vec<_> = children.filter_map(|c| cancel_notice(view, c)).collect();
    if !publishes(view) && view.phase != OperationPhase::Validating {
        notices.extend(release_notice(view));
    }
    notices
}

/// When the fork's children must have settled, in Unix milliseconds: their time counts from the
/// seal of the checkpoint. Until then it is when the parent must have been captured, whose hook may
/// take as long as all of a child's time.
pub fn child_deadline<P: Ports>(ctx: &Context<P>, view: &InternalOperationView) -> i64 {
    let lifetime = i64::try_from(ctx.settings.fork_child_deadline.as_millis());
    let lifetime = lifetime.unwrap_or(i64::MAX);
    if let Some(sealed_at) = sealed_at(view) {
        return sealed_at.saturating_add(lifetime);
    }
    let plan = view.coordinator_plan.as_ref();
    let source = plan.and_then(|plan| plan.fork_source_request.as_ref());
    source
        .and_then(|source| source.not_after_ms)
        .unwrap_or_else(|| {
            i64::try_from(plan.map_or(0, |plan| plan.accepted_at))
                .unwrap_or(i64::MAX)
                .saturating_add(lifetime)
        })
}

fn sealed_at(view: &InternalOperationView) -> Option<i64> {
    let progress = view.artifact_progress.as_ref();
    progress.and_then(|progress| progress.sealed_at)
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
        memory_guard: parent.memory_guard.clone(),
        idle_reclaim: parent.idle_reclaim.clone(),
        effective_lifecycle: parent.effective_lifecycle.clone(),
        network: child_network(parent, &sources.sealed, authority),
        labels: child
            .labels
            .clone()
            .unwrap_or_else(|| parent.labels.clone()),
        remote_memory: child.remote_memory.clone(),
        rootfs: child.rootfs.clone(),
        archive_target: child.archive_target,
        archive_after_secs: child.archive_after_secs,
        replica_period_secs: child.replica_period_secs,
    })
}

fn source_failed(d: &NodeOperationDisposition) -> Option<InternalError> {
    match judge_build(d) {
        Build::Failed(e) => Some(e),
        _ => None,
    }
}

/// How far the capture of the parent is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Capture {
    /// Not sealed yet, or the parent's node does not say.
    Open,
    /// Sealed at the parent's node.
    Sealed,
    /// It failed.
    Failed,
    /// The parent's node left the cell: nothing will capture it.
    Gone,
}

/// A write of the operation under way.
type Write = Pin<Box<dyn Future<Output = CallResult<InternalOperationView>> + Send>>;

/// One pass of one fork.
struct Pass<'a, P: Ports> {
    ctx: &'a Context<P>,
    registry: &'a Registry,
    lease: &'a Lease,
    view: InternalOperationView,
    parent_node: NodeInstanceKey,
    parent_id: String,
    fork_source: NodeForkSourceRequest,
    accepted_at: u64,
    publish: bool,
    capture: Capture,
    /// Why the capture failed.
    capture_error: Option<InternalError>,
    source: Source,
    sources: Option<Sources>,
    /// The parent's node left a question unanswered.
    silent: bool,
}

/// Drives one fork as far as it goes now.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<Outcome>
where
    P::Store: Clone,
{
    let plan = view.coordinator_plan.clone().unwrap_or_default();
    let (Some(parent_node), Some(fork_source), Some(parent_id)) = (
        plan.source_node,
        plan.fork_source_request,
        view.sandbox_id.clone(),
    ) else {
        return MalformedSnafu {
            what: "a fork",
            reason: "the plan names no parent node or fork source".to_owned(),
        }
        .fail();
    };
    let unnamed = plan.fork_network_authority.is_none() || plan.fork_virt.is_none();
    if !view.children.is_empty() && unnamed {
        // The parent's own epoch and ceiling are no stand-in, nor is its node's kind: nothing
        // starts under them.
        let error = internal_error(
            InternalErrorCode::InvalidRequest,
            "the fork's plan names no network authority or no kind of node",
            false,
        );
        fail_with(&ctx.store, lease, &view, error).await?;
        return Ok(Outcome::Done);
    }
    let pass = Pass {
        ctx,
        registry,
        lease,
        parent_node,
        parent_id,
        fork_source,
        accepted_at: plan.accepted_at,
        publish: publishes(&view),
        capture: Capture::Open,
        capture_error: None,
        source: Source::Waiting,
        sources: None,
        silent: false,
        view,
    };
    pass.run().await
}

impl<P: Ports> Pass<'_, P>
where
    P::Store: Clone,
{
    fn children_late(&self) -> bool {
        self.ctx.now_ms() >= child_deadline(self.ctx, &self.view)
    }

    async fn run(mut self) -> Result<Outcome> {
        // The deadline first: it holds whatever the parent's node answers.
        let late = self.children_late();
        let mut changed = follow_registry(&mut self.view.children, self.registry);
        if late {
            changed |= self.expire_children().await?;
        }
        if changed {
            self.write(|_| {}).await?;
        }
        let target = self.registry.target(&self.parent_node);
        match &target {
            Some(target) => {
                self.read_capture(target, !late).await?;
                self.seal_and_publish(target).await?;
            }
            None => self.capture = Capture::Gone,
        }
        if self.settle_unservable() {
            self.write(|_| {}).await?;
        }
        if !late && self.sources.is_some() {
            self.send(target.as_ref()).await?;
        }
        self.finish(target.as_ref()).await
    }

    async fn write(
        &mut self,
        change: impl FnOnce(&mut agentrun_internal_api::models::OperationUpdateRequest),
    ) -> Result<()> {
        self.view = milestone(&self.ctx.store, self.lease, &self.view, change).await?;
        Ok(())
    }

    /// Why a child that no node was asked for ends at its deadline.
    fn late(&self) -> InternalError {
        let words = match sealed_at(&self.view) {
            Some(_) => "the fork's child deadline passed",
            None => "the parent was not captured in the time that the fork gives it",
        };
        internal_error(InternalErrorCode::AttemptExpired, words, false)
    }

    /// Settles the children past their deadline; answers whether one changed.
    async fn expire_children(&mut self) -> Result<bool> {
        let late = self.late();
        let mut changed = reject_owed(&mut self.view.children, &late);
        let slots = to_cancel(&self.view.children);
        if slots.is_empty() {
            return Ok(changed);
        }
        self.lease.check()?;
        let mut cancels = Vec::with_capacity(slots.len());
        for child in &self.view.children {
            if slots.contains(&child.slot) {
                cancels.push(cancel(self.ctx, self.registry, child));
            }
        }
        let answers = join_limited(cancels, CANCEL_CONCURRENCY).await;
        let mut owed = Vec::new();
        for (slot, answer) in slots.iter().zip(answers) {
            let at = self.view.children.iter().position(|c| c.slot == *slot);
            let Some(at) = at else {
                continue;
            };
            let (state, words) = match answer {
                Some(NodeCancelCreateOutcome::Ready) => {
                    changed |= apply(&mut self.view.children[at], ChildOutcome::Ready);
                    continue;
                }
                Some(NodeCancelCreateOutcome::Ended) => (
                    OperationChildState::Rejected,
                    "the child was cancelled at its deadline",
                ),
                None => {
                    owed.extend(cancel_notice(&self.view, &self.view.children[at]));
                    (
                        OperationChildState::Indeterminate,
                        "the child's cancel is owed to its node",
                    )
                }
            };
            let child = &mut self.view.children[at];
            child.state = state;
            child.error = Some(internal_error(
                InternalErrorCode::AttemptCancelled,
                words,
                false,
            ));
            changed = true;
        }
        self.owe(owed).await?;
        Ok(changed)
    }

    async fn owe(&self, notices: Vec<NodeNoticeRequest>) -> Result<()> {
        if notices.is_empty() {
            return Ok(());
        }
        self.lease.check()?;
        let batch = NodeNoticeBatch { notices };
        let owed = self.ctx.store.owe_notices(&batch).await;
        owed.map_err(call("owe a node notice"))
    }

    /// Reads the capture of the parent at its node, and asks for it where nobody did and
    /// `may_ask`. A node that was just asked is looked at again for about two seconds: a capture
    /// is short, and every child waits for it.
    async fn read_capture(&mut self, target: &NodeTarget, may_ask: bool) -> Result<()> {
        let operation = self.fork_source.mutation.operation_id;
        let mut asked = false;
        let mut wait = CAPTURE_POLL_FIRST;
        for _ in 0..=CAPTURE_POLLS {
            match self.ctx.nodes.disposition(target, operation).await {
                Ok(answer) => {
                    if let Some(error) = source_failed(&answer) {
                        self.capture = Capture::Failed;
                        self.capture_error = Some(error);
                        return Ok(());
                    }
                    if let (Some(sealed), Some(parent)) =
                        (answer.fork_source_sealed, answer.sandbox)
                    {
                        self.capture = Capture::Sealed;
                        self.source = Source::ParentOnly;
                        self.sources = Some(Sources {
                            parent,
                            sealed,
                            ready: None,
                        });
                        return Ok(());
                    }
                    if !asked {
                        return Ok(());
                    }
                }
                Err(e) if e.is(InternalErrorCode::NotFound) => {
                    if asked || !may_ask {
                        return Ok(());
                    }
                    if !self.ask_capture(target).await? {
                        return Ok(());
                    }
                    asked = true;
                }
                Err(_) => {
                    self.silent = true;
                    return Ok(());
                }
            }
            if !self.lease.valid() || self.children_late() {
                return Ok(());
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(CAPTURE_POLL_MAX);
        }
        Ok(())
    }

    /// Asks the parent's node for the capture; answers whether it took the request.
    async fn ask_capture(&mut self, target: &NodeTarget) -> Result<bool> {
        self.lease.check()?;
        let nodes = &self.ctx.nodes;
        let asked = nodes.fork_source(target, &self.parent_id, &self.fork_source);
        match asked.await {
            Ok(_) => {}
            // Asked again, the node would refuse it again, and the caller is to hear why.
            Err(e) if e.is_final() => {
                self.capture = Capture::Failed;
                self.capture_error = e.body().cloned();
                return Ok(false);
            }
            Err(error) => {
                tracing::debug!(operation_id = %self.view.operation_id, error = %error, "a fork source was not captured");
                self.silent = true;
                return Ok(false);
            }
        }
        if self.view.phase == OperationPhase::Validating {
            self.write(|u| {
                u.status = OperationStatus::Running;
                u.phase = OperationPhase::Checkpointing;
            })
            .await?;
        }
        Ok(true)
    }

    fn progress(&self) -> Option<ArtifactProgressState> {
        self.view.artifact_progress.as_ref().map(|p| p.state)
    }

    /// Records the seal of the checkpoint and, where the fork asks it, publishes it.
    async fn seal_and_publish(&mut self, target: &NodeTarget) -> Result<()> {
        let Some(sources) = &self.sources else {
            return Ok(());
        };
        if matches!(
            self.progress(),
            None | Some(ArtifactProgressState::Building)
        ) {
            self.lease.check()?;
            let sealed = &sources.sealed.artifact;
            let artifact = &self.fork_source.artifact_id;
            if let Some(error) = publication::seal(self.ctx, artifact, sealed).await? {
                // Nothing can start from a checkpoint the store does not know, and nothing keeps
                // it: the node drops it.
                self.capture = Capture::Failed;
                self.capture_error = Some(error);
                self.sources = None;
                let dropped = release_notice(&self.view);
                return self.owe(dropped.into_iter().collect()).await;
            }
            let sealed_at = self.ctx.now_ms();
            self.write(|u| {
                u.status = OperationStatus::Running;
                u.phase = OperationPhase::Distributing;
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::Sealed,
                    manifest_digest: None,
                    ready_revision: None,
                    error: None,
                    sealed_at: Some(sealed_at),
                });
            })
            .await?;
        }
        if self.publish {
            self.follow_publication(target).await?;
        }
        Ok(())
    }

    /// Asks how the publication stands. A question without an answer changes nothing: the
    /// parent's own children go on.
    async fn follow_publication(&mut self, target: &NodeTarget) -> Result<()> {
        if self.progress() == Some(ArtifactProgressState::PublicationFailed) {
            self.source = Source::PublicationFailed;
            return Ok(());
        }
        let artifact = &self.fork_source.artifact_id;
        match publication::drive(self.ctx, self.lease, target, artifact).await {
            Ok(Published::Ready(record, holder)) => {
                if let Some(sources) = self.sources.as_mut() {
                    sources.ready = ready_descriptor(&record, holder);
                }
                self.source = Source::Everywhere;
                if self.progress() != Some(ArtifactProgressState::Ready) {
                    let sealed_at = sealed_at(&self.view);
                    self.write(|u| {
                        u.artifact_progress = Some(ArtifactProgress {
                            state: ArtifactProgressState::Ready,
                            manifest_digest: record.manifest_digest.clone(),
                            ready_revision: record.ready_revision,
                            error: None,
                            sealed_at,
                        });
                    })
                    .await?;
                }
            }
            Ok(Published::Failed(reason)) => {
                self.source = Source::PublicationFailed;
                let failed = not_published(&self.view, reason);
                self.write(|u| u.artifact_progress = Some(failed)).await?;
            }
            Ok(Published::Waiting(_)) => {}
            Err(error) => {
                tracing::debug!(operation_id = %self.view.operation_id, error = ?error, "a fork's publication was not followed");
                self.silent = true;
            }
        }
        Ok(())
    }

    /// Settles the children that no source will serve; answers whether one changed.
    fn settle_unservable(&mut self) -> bool {
        let children = &mut self.view.children;
        match self.capture {
            Capture::Gone => reject_owed(children, &parent_gone()),
            Capture::Failed => {
                let error = self.capture_error.get_or_insert_with(|| {
                    internal_error(
                        InternalErrorCode::Internal,
                        "the parent was not captured",
                        true,
                    )
                });
                reject_owed(children, error)
            }
            Capture::Open | Capture::Sealed => {
                self.source == Source::PublicationFailed
                    && settle_unpublished(children, &self.parent_node)
            }
        }
    }

    /// Names every child that a node can be asked for now, each at its head candidate. Answers the
    /// slots of the named, and of those whose candidate cannot be asked, which the next pass
    /// settles.
    fn name_children(&mut self, held: impl Fn(u32) -> bool) -> (Vec<u32>, Vec<u32>) {
        let (mut named, mut left) = (Vec::new(), Vec::new());
        for at in 0..self.view.children.len() {
            let child = &self.view.children[at];
            let slot = child.slot;
            if !owed(child) || held(slot) || !servable(child, &self.parent_node, self.source) {
                continue;
            }
            let head = child.nodes.first();
            let record = head.and_then(|head| self.registry.get(head));
            let id = record
                .filter(|record| record.admitted)
                .and_then(|record| child_id(&self.view, self.accepted_at, slot, record));
            if id.is_none() {
                left.push(slot);
                continue;
            }
            let operation = self.view.operation_id;
            let child = &mut self.view.children[at];
            child.sandbox_id = id;
            child.node_operation_id = Some(operation);
            named.push(slot);
        }
        (named, left)
    }

    /// The request for the child in `slot` as it is named, and whom to ask; none where its node
    /// cannot be asked, which the next pass settles.
    fn prepare(&self, slot: u32) -> Option<(NodeTarget, NodeMaterializeRequest)> {
        let child = self.view.children.iter().find(|c| c.slot == slot)?;
        let head = child.nodes.first()?.clone();
        let record = self.registry.get(&head).filter(|r| r.admitted)?;
        let request = materialize_request(
            &self.view,
            child,
            child.sandbox_id.clone()?,
            head,
            &self.parent_node,
            self.sources.as_ref()?,
        )?;
        Some((NodeTarget::of(record), request))
    }

    /// Sends the children until none is left that can be sent now.
    async fn send(&mut self, target: Option<&NodeTarget>) -> Result<()> {
        let limit = self.ctx.settings.fork_child_concurrency.max(1);
        let mut calls: JoinSet<(u32, ChildOutcome)> = JoinSet::new();
        let mut at_node: BTreeMap<NodeIdentity, usize> = BTreeMap::new();
        // The children that this pass must not send now: under way, or asked a moment ago.
        let mut held: BTreeMap<u32, Option<Instant>> = BTreeMap::new();
        let mut asked: BTreeMap<u32, (NodeIdentity, usize)> = BTreeMap::new();
        // The children that this pass named and did not send yet; those of them whose names wait
        // for a write, and those that the write under way takes along.
        let mut unsent: BTreeSet<u32> = BTreeSet::new();
        let mut unwritten: Vec<u32> = Vec::new();
        let mut carried: Vec<u32> = Vec::new();
        let mut writing: Option<Write> = None;
        let mut dirty = false;
        let mut write_wait = WRITE_AGAIN_FIRST;
        let mut write_at = Instant::now();
        let mut look =
            tokio::time::interval_at(Instant::now() + PUBLICATION_PERIOD, PUBLICATION_PERIOD);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let open = self.lease.valid() && !self.children_late();
            if open {
                let (named, left) = self.name_children(|slot| held.contains_key(&slot));
                held.extend(named.iter().chain(&left).map(|slot| (*slot, None)));
                dirty |= !named.is_empty();
                unsent.extend(&named);
                unwritten.extend(named);
            }
            // Fill the places.
            while open && calls.len() < limit {
                let now = Instant::now();
                let back = |slot: u32| match held.get(&slot) {
                    Some(Some(until)) => *until > now,
                    Some(None) => true,
                    None => false,
                };
                let children = &self.view.children;
                let next = next_to_send(children, &self.parent_node, self.source, &at_node, back);
                let Some(slot) = next else {
                    break;
                };
                held.insert(slot, None);
                let Some((node, request)) = self.prepare(slot) else {
                    continue;
                };
                let sent_before = !unsent.remove(&slot);
                let at = NodeIdentity::of_key(&request.expected_instance);
                *at_node.entry(at.clone()).or_default() += 1;
                let attempts = asked.get(&slot).map_or(0, |(_, attempts)| *attempts);
                asked.insert(slot, (at, attempts));
                let nodes = self.ctx.nodes.clone();
                calls.spawn(async move { (slot, ask(&nodes, &node, &request, sent_before).await) });
            }
            if !open && self.lease.valid() && calls.is_empty() && writing.is_none() {
                // Their deadline passed, and nothing is to be cancelled of a child never sent.
                let late = self.late();
                let children = self.view.children.iter_mut();
                for child in children.filter(|child| unsent.contains(&child.slot)) {
                    reject(child, late.clone());
                    dirty = true;
                }
                unsent.clear();
            }
            // One write at a time; the next one takes along what settles while it runs.
            if dirty && writing.is_none() && self.lease.writable() && write_at <= Instant::now() {
                let store = self.ctx.store.clone();
                let update = update_of(self.lease, &self.view);
                let id = self.view.operation_id;
                writing = Some(Box::pin(async move {
                    store.update_operation(id, &update).await
                }));
                dirty = false;
                carried = std::mem::take(&mut unwritten);
            }
            if !self.lease.writable() {
                // Another worker has the fork: what runs goes on at its node, and that worker
                // finds each child by its ID.
                calls.detach_all();
                return self.lease.check_write();
            }
            if calls.is_empty() && writing.is_none() {
                if !dirty {
                    return Ok(());
                }
                // Only the write is left, and the lease no longer runs: the next pass asks again.
                self.lease.check()?;
            }
            let publishing = self.publish && self.source == Source::ParentOnly;
            // A child that is due and was not sent found no place, or a lease in doubt: the end of a
            // call wakes the pass for the one, and a look a little later finds the other settled.
            let now = Instant::now();
            let due = |at: &Instant| if *at > now { *at } else { now + ASK_AGAIN[0] };
            let again = held.values().flatten().map(due).min();
            tokio::select! {
                Some(joined) = calls.join_next(), if !calls.is_empty() => {
                    // What ended beside it goes into the same write.
                    let mut ended = vec![joined];
                    while let Some(joined) = calls.try_join_next() {
                        ended.push(joined);
                    }
                    for (slot, outcome) in ended.into_iter().flatten() {
                        let mut attempt = 0;
                        if let Some((node, attempts)) = asked.get_mut(&slot) {
                            if let Some(running) = at_node.get_mut(node) {
                                *running = running.saturating_sub(1);
                            }
                            attempt = *attempts;
                            *attempts += 1;
                        }
                        if matches!(outcome, ChildOutcome::Unknown(_)) {
                            let wait = ASK_AGAIN[attempt.min(ASK_AGAIN.len() - 1)];
                            held.insert(slot, Some(Instant::now() + wait));
                        } else {
                            held.remove(&slot);
                            asked.remove(&slot);
                        }
                        let child = self.view.children.iter_mut().find(|c| c.slot == slot);
                        dirty |= child.is_some_and(|child| apply(child, outcome));
                    }
                    dirty |= follow_registry(&mut self.view.children, self.registry);
                }
                written = async {
                    match writing.as_mut() {
                        Some(write) => write.await,
                        None => std::future::pending().await,
                    }
                }, if writing.is_some() => {
                    writing = None;
                    match written {
                        Ok(next) => {
                            // The children may have moved on since: only the revision is taken.
                            self.view.revision = next.revision;
                            write_wait = WRITE_AGAIN_FIRST;
                            for slot in carried.drain(..) {
                                held.remove(&slot);
                            }
                        }
                        Err(error) => {
                            if error.is_final() {
                                self.lease.lose();
                            }
                            tracing::debug!(operation_id = %self.view.operation_id, error = %error, "a fork's children were not written");
                            dirty = true;
                            unwritten.append(&mut carried);
                            write_at = Instant::now() + write_wait;
                            write_wait = (write_wait * 2).min(WRITE_AGAIN_MAX);
                        }
                    }
                }
                () = tokio::time::sleep_until(write_at), if dirty && writing.is_none() => {}
                () = async {
                    match again {
                        Some(at) => tokio::time::sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                }, if again.is_some() && !calls.is_empty() => {}
                _ = look.tick(), if publishing && writing.is_none() && !calls.is_empty() => {
                    if let Some(target) = target
                        && let Err(error) = self.follow_publication(target).await
                    {
                        tracing::debug!(operation_id = %self.view.operation_id, error = ?error, "a fork's publication was not recorded");
                    }
                    dirty |= self.settle_unservable();
                }
            }
        }
    }

    /// Ends the fork where nothing is left to wait for.
    async fn finish(mut self, target: Option<&NodeTarget>) -> Result<Outcome> {
        let late = past_deadline(&self.view, self.ctx.now_ms());
        let waits = if self.silent {
            Outcome::Unanswered
        } else {
            Outcome::Waiting
        };
        let children = &self.view.children;
        if !children.iter().all(settled) {
            return Ok(waits);
        }
        let over = matches!(self.capture, Capture::Failed | Capture::Gone);
        let artifact = self.progress();
        let artifact_done = !self.publish
            || matches!(
                artifact,
                Some(ArtifactProgressState::Ready | ArtifactProgressState::PublicationFailed)
            )
            // Nothing was captured by the time that the children had to be ready.
            || (artifact.is_none() && self.children_late());
        // A snapshot has no child that says that its capture is over.
        let captured =
            !children.is_empty() || self.capture != Capture::Open || self.children_late();
        if !(late || over || (artifact_done && captured)) {
            return Ok(waits);
        }
        if !self.publish && !over {
            let released = match (target, self.capture) {
                (Some(target), Capture::Sealed) => {
                    self.lease.check()?;
                    let request = NodeArtifactReleaseRequest {
                        tenant_id: self.view.tenant_id.clone(),
                    };
                    let artifact = &self.fork_source.artifact_id;
                    let nodes = &self.ctx.nodes;
                    nodes
                        .release_artifact(target, artifact, &request)
                        .await
                        .is_ok()
                }
                _ => false,
            };
            if !released {
                self.owe(release_notice(&self.view).into_iter().collect())
                    .await?;
            }
        }
        let unfinished = !artifact_done || artifact.is_none();
        if self.publish && !artifact_done && self.capture != Capture::Failed {
            let words = "the checkpoint was not published before the fork ended";
            self.view.artifact_progress = Some(not_published(&self.view, words.to_owned()));
        }
        let (status, error) = if self.view.children.is_empty() {
            let error = match self.capture {
                Capture::Failed => self.capture_error.take(),
                Capture::Gone if unfinished => Some(parent_gone()),
                Capture::Open | Capture::Sealed if unfinished => {
                    Some(deadline_error(self.view.kind))
                }
                Capture::Gone | Capture::Open | Capture::Sealed => None,
            };
            snapshot_completion(self.progress(), self.publish, error)
        } else {
            completion(&self.view.children)
        };
        self.write(|u| {
            u.status = status;
            u.phase = OperationPhase::Finalizing;
            u.error = error;
        })
        .await?;
        Ok(Outcome::Done)
    }
}

fn parent_gone() -> InternalError {
    internal_error(
        InternalErrorCode::OwnerUnavailable,
        "the parent's node is no longer admitted",
        true,
    )
}

fn not_published(view: &InternalOperationView, reason: String) -> ArtifactProgress {
    ArtifactProgress {
        state: ArtifactProgressState::PublicationFailed,
        manifest_digest: None,
        ready_revision: None,
        error: Some(reason),
        sealed_at: sealed_at(view),
    }
}

/// Cancels one unknown child at its node; none where it does not answer.
async fn cancel<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    child: &InternalOperationChild,
) -> Option<NodeCancelCreateOutcome> {
    let node = child.nodes.first()?;
    let target = registry.target(node)?;
    let request = NodeCancelCreateRequest {
        instance_uid: node.instance_uid,
    };
    let sandbox = child.sandbox_id.as_ref()?;
    let answer = ctx.nodes.cancel_create(&target, sandbox, &request).await;
    answer.ok().map(|answer| answer.outcome)
}

#[cfg(test)]
#[path = "fork.test.rs"]
mod tests;
