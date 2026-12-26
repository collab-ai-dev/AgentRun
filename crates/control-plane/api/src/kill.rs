//! The kill of a sandbox, wherever its run is: at a node, in an archive, or on its way to a node.
//!
//! What it does with what it finds, and what a crash in between leaves, are the rules of
//! [`agentrun_cp_rules::kill`]. This module asks: the hinted node first, which gets the kill at
//! once; then the node the ID's tag names; then the anchor, which it follows for at most
//! [`ROUNDS`] rounds. A sandbox that never moved has no anchor, and its kill is one call to its
//! node and none to the store.

use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_rules::kill::{
    Assignment, EndStep, Ended, FenceStep, KillStep, ROUNDS, on_anchor, on_fence, on_report,
};
use agentrun_domain::IdempotencyKey;
use agentrun_error::PublicCode;
use agentrun_identity::{DigestRoute, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::models::{InternalErrorCode, SandboxAnchor};
use agentrun_internal_api::path::InternalPath;
use http::{Method, StatusCode};

use crate::convert;
use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, Doubt, KillRounds, Tombstone};
use crate::nodes::{self, NodeAnswer, NodeEntry};
use crate::owner::{Asked, Found, OWNER_PATIENCE, Unresolved, ask, unresolved};
use crate::policy::TenantCaller;
use crate::registry::{Incarnation, TagNode};
use crate::restores::RestoreAt;
use crate::service::{ApiService, Reply, mutation, uuid_of};
use crate::store::{decode_reply, encode, refusal_of};

/// How long the node that kept a deleted archive's checkpoint has to let go of it.
const RELEASE: Duration = Duration::from_secs(5);

/// One kill.
struct Kill<'a> {
    service: &'a ApiService,
    caller: &'a TenantCaller,
    sandbox: SandboxId,
    operation: Uuid,
    path: InternalPath,
    body: Vec<u8>,
}

/// A run that is over at its node.
struct Over {
    record: internal::NodeSandboxRecord,
    ended: Ended,
    /// This kill ended it. Else it had ended before.
    by_this: bool,
    /// The node ended it for this kill at an earlier send.
    replayed: bool,
}

/// What a node said to a kill.
enum AtNode {
    Over(Box<Over>),
    /// It does not hold the run.
    NotHeld,
}

impl ApiService {
    /// Kills a sandbox. It answers once the run is over and no anchor names it any more.
    pub async fn kill(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        let empty = serde_json::Map::new();
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesKill,
            &empty,
            key,
        )?;
        let request = internal::NodeKillRequest {
            mutation,
            run: None,
        };
        let kill = Kill {
            service: self,
            caller,
            sandbox,
            operation: uuid_of(operation),
            path: InternalPath::new("/internal/v1/sandboxes")
                .segment(sandbox)
                .verb("kill"),
            body: encode("kill", &request)?,
        };
        kill.run().await
    }

    /// Ends the anchor of the run that `node` says has ended there, as `report` tells of it.
    /// Answers `pending` where a restore of the sandbox decides first.
    pub async fn end_reported(
        &self,
        node: internal::NodeInstanceKey,
        sandbox: SandboxId,
        report: &internal::EndedRunReport,
    ) -> Result<internal::EndedRunOutcome> {
        let invalid = |why| ApiError::refused(PublicCode::InvalidRequest, why);
        let run = Ended {
            tenancy: report
                .tenancy
                .parse()
                .map_err(|_| invalid("the tenancy is no number"))?,
            // An anchor is written for a sandbox that has none only where its node says so.
            archive_in_flight: report.commit_may_land && self.made_by(&node, &sandbox),
            owner: node,
        };
        let killed = report.kill_operation_id;
        for _ in 0..ROUNDS {
            let anchor = self.store().anchor(&sandbox).await?;
            let expect = match on_report(&run, killed.is_some(), anchor.as_ref()) {
                EndStep::Over => return Ok(internal::EndedRunOutcome::Settled),
                EndStep::Wait => return Ok(internal::EndedRunOutcome::Pending),
                EndStep::Bury(expect) => expect,
            };
            let reason = match killed {
                Some(_) => internal::DeletedReason::Killed,
                None => internal::DeletedReason::Expired,
            };
            if let Some(write) = self.bury(&sandbox, expect, reason, killed).await? {
                if let Some(replaced) = &write.replaced {
                    API_METRICS
                        .kill_tombstones_total
                        .with(Tombstone::over(replaced))
                        .inc();
                    self.release_archive(&sandbox, replaced);
                }
                return Ok(internal::EndedRunOutcome::Settled);
            }
        }
        Ok(internal::EndedRunOutcome::Pending)
    }

    /// Whether `node` is the one that minted `sandbox`.
    fn made_by(&self, node: &internal::NodeInstanceKey, sandbox: &SandboxId) -> bool {
        let view = self.nodes().view();
        view.by_tag(&sandbox.tag())
            .is_some_and(|entry| entry.node_id.as_str() == node.node_id)
    }

    /// Writes the tombstone over the anchor of `sandbox` that `expect` states; none where the
    /// anchor is another one by now.
    async fn bury(
        &self,
        sandbox: &SandboxId,
        expect: internal::AnchorExpectation,
        reason: internal::DeletedReason,
        operation_id: Option<Uuid>,
    ) -> Result<Option<internal::AnchorWrite>> {
        let command = internal::AnchorCommand::DeleteAnchorCommand(internal::DeleteAnchorCommand {
            command: internal::delete_anchor_command::Command::Delete,
            expect,
            reason,
            operation_id,
            source: None,
            restore_spec: None,
            // The store fills in what the anchor knows of the sandbox, and this where it knows
            // nothing.
            expires_at: 0,
            node_fence: None,
        });
        let path = InternalPath::new("/internal/v1/anchors").segment(sandbox);
        let body = Some(encode("anchor command", &command)?);
        let written: Result<(StatusCode, internal::AnchorWrite)> =
            self.store().call(Method::PUT, &path, body).await;
        match written {
            Ok((_, write)) => Ok(Some(write)),
            Err(error)
                if matches!(
                    error.peer_code(),
                    Some(InternalErrorCode::AnchorSuperseded | InternalErrorCode::Gone)
                ) =>
            {
                tracing::debug!(%sandbox, "the anchor moved under a kill");
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Tells the node that kept a checkpoint of the deleted archive to let go of it. Its notice
    /// stays owed until the node acknowledges it, so nothing waits for this call.
    fn release_archive(&self, sandbox: &SandboxId, replaced: &SandboxAnchor) {
        let (artifact, source) = match replaced {
            SandboxAnchor::ArchivedAnchor(archived) => (&archived.artifact_id, &archived.source),
            SandboxAnchor::ActiveAnchor(active) => match &active.pending {
                Some(pending) => (&pending.artifact_id, &pending.source),
                None => return,
            },
            SandboxAnchor::DeletedAnchor(_) => return,
        };
        let view = self.nodes().view();
        let Some(node) = view
            .incarnation(&source.node_id, &source.instance_uid)
            .cloned()
        else {
            return;
        };
        let request = internal::NodeArtifactReleaseRequest {
            tenant_id: sandbox.tenant().to_string(),
        };
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact)
            .verb("release");
        let Ok(body) = encode("artifact release", &request) else {
            return;
        };
        let client = Arc::clone(self.client());
        tokio::spawn(async move {
            let told = client
                .send(&node, Method::POST, &path, Some(body), RELEASE)
                .await;
            if let Err(error) = told {
                tracing::debug!(%error, "the node of a deleted archive hears of it by its notice");
            }
        });
    }
}

impl Kill<'_> {
    async fn run(&self) -> Result<Reply<public::Sandbox>> {
        let owner = self.service.owner();
        let mut tried = None;
        let mut over = None;
        if let Some(hinted) = owner.hinted(self.caller.tenant, &self.sandbox).await? {
            match self.at_node(&hinted.node, None).await {
                Ok(AtNode::Over(run)) => {
                    owner.held(&hinted);
                    owner.disowned(&self.sandbox, hinted);
                    over = Some(run);
                }
                Ok(AtNode::NotHeld) => tried = Some(owner.disowned(&self.sandbox, hinted)),
                Err(error) => tried = Some(owner.refused(&self.sandbox, hinted, error)?),
            }
        }
        // The node that a create of the sandbox would reach, where nobody knows the sandbox.
        let mut birth = None;
        let mut step = None;
        if over.is_none() {
            match owner.place(self.sandbox, tried).await.map_err(unresolved)? {
                Found::Held { node, .. } => match self.at_node(&node, None).await? {
                    AtNode::Over(run) => over = Some(run),
                    // It moved since: its anchor says where.
                    AtNode::NotHeld => {}
                },
                // It says so to whoever asks; to the kill that ended the run it says it again.
                Found::Ended { node, record } => match self.at_node(&node, record).await? {
                    AtNode::Over(run) => over = Some(run),
                    AtNode::NotHeld => {}
                },
                Found::Anchored(anchor) => {
                    step = Some(on_anchor(self.operation, None, Some(&anchor)));
                }
                Found::Absent(node) => {
                    birth = node;
                    step = Some(KillStep::CancelCreate);
                }
            }
        }
        if let Some(run) = &over {
            match run.ended.anchor_to_expect() {
                Some(expect) => step = Some(KillStep::Bury(expect)),
                None => return self.ended(over, None),
            }
        }
        for round in 1..=ROUNDS {
            let now = match step.take() {
                Some(step) => step,
                None => {
                    let anchor = self.service.store().anchor(&self.sandbox).await?;
                    let ended = over.as_ref().map(|run| &run.ended);
                    on_anchor(self.operation, ended, anchor.as_ref())
                }
            };
            let expect = match now {
                KillStep::Bury(expect) => expect,
                KillStep::End { owner, expect } => {
                    // Its host may be gone, and the run with it.
                    if let Some(node) = self.node_of(&owner).await?
                        && let AtNode::Over(run) = self.at_node(&node, None).await?
                    {
                        over = Some(run);
                    }
                    expect
                }
                KillStep::Fence(assignment) => match self.fence(&assignment).await? {
                    Some(AtNode::NotHeld) => {
                        // The restore ended between the two questions: it is asked about again.
                        step = Some(KillStep::Fence(assignment));
                        continue;
                    }
                    Some(AtNode::Over(run)) => {
                        over = Some(run);
                        assignment.expectation()
                    }
                    None => assignment.expectation(),
                },
                KillStep::CancelCreate => match self.cancel_create(birth.take()).await? {
                    Some(run) => {
                        let expect = run.ended.anchor_to_expect();
                        over = Some(run);
                        match expect {
                            Some(expect) => expect,
                            None => return self.ended(over, None),
                        }
                    }
                    None => return Err(unresolved(Unresolved::NotFound)),
                },
                KillStep::Replay(tombstone) => {
                    let body = convert::deleted(&tombstone)?.ok_or_else(gone)?;
                    return Ok(ok(body, true));
                }
                KillStep::Gone => return self.ended(over, None),
            };
            let killed = internal::DeletedReason::Killed;
            let written = (self.service)
                .bury(&self.sandbox, expect, killed, Some(self.operation))
                .await?;
            if let Some(write) = written {
                API_METRICS
                    .kill_rounds_total
                    .with(KillRounds::of(round))
                    .inc();
                return self.ended(over, Some(write));
            }
            // The anchor moved: what it says now decides, never the node that was asked first.
        }
        API_METRICS.kill_rounds_total.with(KillRounds::Spent).inc();
        Err(unresolved(Unresolved::OwnerUnavailable(Doubt::Moving)))
    }

    /// Sends the kill to `node`, whose ended row of the sandbox may be `known`.
    async fn at_node(
        &self,
        node: &NodeEntry,
        known: Option<Arc<internal::NodeSandboxRecord>>,
    ) -> Result<AtNode> {
        let client = self.service.client();
        let body = Some(self.body.clone());
        let reply = client
            .send(node, Method::POST, &self.path, body, nodes::VM_WORK)
            .await?;
        if reply.status.is_success() {
            let answer: NodeAnswer<internal::NodeSandboxRecord> = nodes::answer_of(node, &reply)?;
            let run = self.over(answer.body, true, answer.replayed)?;
            return Ok(AtNode::Over(run));
        }
        let refusal = refusal_of(node.peer(), &reply);
        match refusal.peer_code() {
            Some(InternalErrorCode::NotFound) => Ok(AtNode::NotHeld),
            // It ended there before. Its row says whether it leaves an anchor behind.
            Some(InternalErrorCode::Gone) => {
                let asked = match known {
                    Some(record) => Asked::Ended(Some(record)),
                    None => ask(client, node, &self.sandbox, OWNER_PATIENCE).await,
                };
                match asked {
                    Asked::Ended(Some(record)) => {
                        let run = self.over(record.as_ref().clone(), false, false)?;
                        Ok(AtNode::Over(run))
                    }
                    Asked::Ended(None) => Err(refusal),
                    Asked::NotHeld => Ok(AtNode::NotHeld),
                    Asked::Behind => Err(doubt(Doubt::TableBehind)),
                    Asked::Holds(_) | Asked::Unavailable(_) => Err(doubt(Doubt::OwnerSilent)),
                }
            }
            _ => Err(refusal),
        }
    }

    fn over(
        &self,
        record: internal::NodeSandboxRecord,
        by_this: bool,
        replayed: bool,
    ) -> Result<Box<Over>> {
        let ended = Ended::said_by(&record).ok_or_else(|| doubt(Doubt::OwnerSilent))?;
        Ok(Box::new(Over {
            record,
            ended,
            by_this,
            replayed,
        }))
    }

    /// Ends what the pending restore `assignment` left at its target; none where nothing runs
    /// there and nothing can start.
    async fn fence(&self, assignment: &Assignment) -> Result<Option<AtNode>> {
        let Some(node) = self.node_of(&assignment.owner).await? else {
            return Ok(None);
        };
        let restore = RestoreAt {
            client: self.service.client(),
            target: &node,
            sandbox: self.sandbox,
            tenancy: &assignment.tenancy,
            operation_id: assignment.operation_id,
        };
        let answer = restore.fence(assignment.lease_until).await?;
        match on_fence(answer.outcome) {
            FenceStep::Bury => Ok(None),
            FenceStep::End => self.at_node(&node, None).await.map(Some),
        }
    }

    /// The node an anchor names; none where the registry proves that its incarnation is gone, and
    /// with it every run it had.
    async fn node_of(&self, owner: &internal::NodeInstanceKey) -> Result<Option<Arc<NodeEntry>>> {
        match self.service.owner().registry().incarnation(owner).await {
            Incarnation::Callable(node) => Ok(Some(node)),
            Incarnation::Withdrawn => Ok(None),
            Incarnation::NotCallable => Err(doubt(Doubt::NotAdmitted)),
            Incarnation::Unknown => Err(doubt(Doubt::OwnerNotInTable)),
        }
    }

    /// Has the sandbox's birth node refuse the create that may still be on its way; answers the
    /// run where the create was faster. The node forgets the refusal once no such create can come.
    async fn cancel_create(&self, birth: Option<Arc<NodeEntry>>) -> Result<Option<Box<Over>>> {
        let service = self.service;
        let node = match birth {
            Some(node) => node,
            None => match service.owner().registry().tag_node(&self.sandbox).await {
                TagNode::Node(node) => node,
                TagNode::Unknown => return Ok(None),
                TagNode::NotCallable(_) => return Err(doubt(Doubt::NotAdmitted)),
                TagNode::Behind => return Err(doubt(Doubt::TableBehind)),
            },
        };
        let request = internal::NodeCancelCreateRequest {
            instance_uid: node.instance,
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(self.sandbox)
            .verb("cancel-create");
        let body = Some(encode("create cancel", &request)?);
        let reply = service
            .client()
            .send(&node, Method::POST, &path, body, nodes::VM_WORK)
            .await?;
        if !reply.status.is_success() {
            return Err(refusal_of(node.peer(), &reply));
        }
        let answer: internal::NodeCancelCreateAnswer = decode_reply(node.peer(), &reply)?;
        match answer.outcome {
            internal::NodeCancelCreateOutcome::Ended => Ok(None),
            // Stock that no create took is no sandbox of its tenant's: the tenant finds nothing
            // under its ID, and cannot end it.
            internal::NodeCancelCreateOutcome::Ready if is_stock(&answer) => Ok(None),
            internal::NodeCancelCreateOutcome::Ready => match self.at_node(&node, None).await? {
                AtNode::Over(run) => Ok(Some(run)),
                AtNode::NotHeld => Err(doubt(Doubt::Moving)),
            },
        }
    }

    /// The answer of a kill that is done: `over` is the run it met, `write` the tombstone it
    /// wrote.
    fn ended(
        &self,
        over: Option<Box<Over>>,
        write: Option<internal::AnchorWrite>,
    ) -> Result<Reply<public::Sandbox>> {
        let replaced = write.as_ref().and_then(|write| write.replaced.as_ref());
        if let Some(replaced) = replaced {
            API_METRICS
                .kill_tombstones_total
                .with(Tombstone::over(replaced))
                .inc();
            self.service.release_archive(&self.sandbox, replaced);
        }
        let refund = || {
            self.service
                .quota()
                .ended(self.sandbox, &self.caller.policy);
        };
        match over {
            Some(run) if run.by_this => {
                let replayed = run.replayed && replaced.is_none();
                if !replayed {
                    refund();
                }
                let mut record = run.record;
                record.state = internal::NodeSandboxLifecycle::Killing;
                Ok(ok(convert::record(&record, None)?, replayed))
            }
            // The run had ended before this kill, which wrote the tombstone it lacked.
            Some(_) => Err(gone()),
            None => {
                let Some(internal::AnchorWrite {
                    anchor: SandboxAnchor::DeletedAnchor(tombstone),
                    ..
                }) = &write
                else {
                    return Err(gone());
                };
                if replaced.is_some() {
                    refund();
                }
                let body = convert::deleted(tombstone)?.ok_or_else(gone)?;
                Ok(ok(body, replaced.is_none()))
            }
        }
    }
}

fn ok(body: public::Sandbox, replayed: bool) -> Reply<public::Sandbox> {
    Reply {
        status: StatusCode::OK,
        body,
        replayed,
    }
}

fn gone() -> ApiError {
    ApiError::refused(PublicCode::Gone, "the sandbox ended")
}

fn doubt(doubt: Doubt) -> ApiError {
    unresolved(Unresolved::OwnerUnavailable(doubt))
}

/// Whether a cancelled create's sandbox is idle stock.
fn is_stock(answer: &internal::NodeCancelCreateAnswer) -> bool {
    let state = answer.sandbox.as_ref().map(|record| record.state);
    state == Some(internal::NodeSandboxLifecycle::Warm)
}
