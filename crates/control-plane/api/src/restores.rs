//! What a node is asked about the restore an anchor assigns to it: how it stands, that it may
//! never start, and that its run is discarded. A resume, a kill and a move ask alike.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::planner::StartAnswer;
use agentrun_cp_rules::settle::{Contact, Evidence, Unanswered, is_silent};
use agentrun_identity::{ExecutionId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    self as internal, ActiveAnchor, InternalErrorCode, NodeResumeReady, SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use http::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::time::Instant;

use crate::error::{ApiError, Result};
use crate::nodes::{NodeAnswer, NodeClient, NodeEntry};
use crate::registry::Incarnation;
use crate::service::ApiService;
use crate::store::{decode_reply, encode, refusal_of};
use crate::targets;

/// How long a node has for its answer: it only reads and writes its records.
pub(crate) const NODE_CALL: Duration = Duration::from_secs(10);

/// How long a target has to say how a restore stands: it only reads its records.
const STATUS_PATIENCE: Duration = Duration::from_secs(2);

/// The first and the longest pause between two questions about one restore.
const LOOKS: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(1));

/// How often a driver that waits for its restore looks whether the target still speaks.
const WATCH: Duration = Duration::from_secs(2);

/// Pauses that double, up to a second.
pub(crate) struct Pauses(Duration);

impl Pauses {
    pub fn new() -> Self {
        Pauses(LOOKS.0)
    }

    pub async fn wait(&mut self) {
        tokio::time::sleep(agentrun_fact_wire::follow::spread(self.0, 0.25)).await;
        self.0 = (self.0 * 2).min(LOOKS.1);
    }
}

/// What a restore takes from its tenant's policy as it is now, whichever way it comes about: a
/// resume of an archive, a move, the recovery of a lost host. A checkpoint never carries a policy,
/// since the policy may have changed while the sandbox was at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RestorePolicy {
    pub archive_after_secs: Option<u64>,
    pub archive_target: internal::ArchiveTarget,
    pub replica_period_secs: Option<u64>,
}

impl RestorePolicy {
    pub fn of(policy: &internal::TenantPolicy) -> Self {
        RestorePolicy {
            archive_after_secs: crate::pause::own_pause_delay(policy),
            archive_target: policy.archive_target,
            replica_period_secs: policy.replica_period_secs,
        }
    }
}

/// The questions a target leaves unanswered in a row.
#[derive(Debug, Default)]
pub(crate) struct Silence(Option<(Instant, u32)>);

impl Silence {
    pub fn heard(&mut self) {
        self.0 = None;
    }

    /// A question asked at `asked` had no answer.
    pub fn missed(&mut self, asked: Instant) {
        let (_, count) = self.0.get_or_insert((asked, 0));
        *count += 1;
    }

    fn unanswered(&self) -> Unanswered {
        self.0
            .map_or_else(Unanswered::default, |(since, count)| Unanswered {
                count,
                for_ms: i64::try_from(since.elapsed().as_millis()).unwrap_or(i64::MAX),
            })
    }
}

/// What is known of a restore, with the ready answer of one that runs.
pub(crate) struct Word {
    pub evidence: Evidence,
    pub ready: Option<(Arc<NodeEntry>, NodeResumeReady)>,
}

impl From<Evidence> for Word {
    fn from(evidence: Evidence) -> Self {
        Word {
            evidence,
            ready: None,
        }
    }
}

/// How the call that carries a restore ended.
pub(crate) enum Sent {
    Answered(Box<Result<NodeAnswer<NodeResumeReady>>>),
    /// Its target is lost, or says without it how the restore ended.
    Overtaken(Box<Word>),
}

impl Sent {
    /// What it says of the target to the placement step.
    pub fn said(&self) -> StartAnswer {
        match self {
            Sent::Answered(answered) => targets::said(answered),
            Sent::Overtaken(word) if word.ready.is_some() => StartAnswer::Started,
            Sent::Overtaken(_) => StartAnswer::Unanswered,
        }
    }
}

/// The restore that an anchor waits for, and what is learned of it.
#[derive(Clone, Copy)]
pub(crate) struct Awaited<'a> {
    pub service: &'a ApiService,
    pub sandbox: SandboxId,
    pub active: &'a ActiveAnchor,
    pub pending: &'a internal::PendingRestore,
}

impl<'a> Awaited<'a> {
    /// `None` where `active` waits for none.
    pub fn of(
        service: &'a ApiService,
        sandbox: SandboxId,
        active: &'a ActiveAnchor,
    ) -> Option<Self> {
        let pending = active.pending.as_ref()?;
        Some(Awaited {
            service,
            sandbox,
            active,
            pending,
        })
    }

    /// Sends `target` the restore, and waits for its answer as long as the target can still be
    /// there.
    pub async fn send(
        &self,
        target: &Arc<NodeEntry>,
        restore: Vec<u8>,
        deadline: Duration,
    ) -> Sent {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(self.sandbox)
            .verb("restore");
        let client = self.service.client();
        let call =
            client.verb::<NodeResumeReady>(target, Method::POST, &path, Some(restore), deadline);
        tokio::pin!(call);
        let mut silence = Silence::default();
        let mut no_run = false;
        loop {
            tokio::select! {
                answered = &mut call => return Sent::Answered(Box::new(answered)),
                () = tokio::time::sleep(WATCH) => {}
            }
            if contact(self.service, target) == Contact::Live {
                silence.heard();
            }
            // The answer may never come, though the target is there: a kill ended the restore, or
            // the call was lost on its way. The target is asked beside it.
            let word = tokio::select! {
                answered = &mut call => return Sent::Answered(Box::new(answered)),
                word = self.ask(&mut silence) => word,
            };
            match word {
                Ok(word) => match word.evidence {
                    Evidence::Withdrawn | Evidence::Silent => {
                        return Sent::Overtaken(Box::new(word));
                    }
                    Evidence::Status(internal::NodeRestoreState::Running) => {
                        return Sent::Overtaken(Box::new(word));
                    }
                    // Its answer says more, if it is on its way: it has until the next look.
                    Evidence::Status(
                        internal::NodeRestoreState::Failed | internal::NodeRestoreState::Unknown,
                    ) => {
                        if no_run {
                            return Sent::Overtaken(Box::new(word));
                        }
                        no_run = true;
                    }
                    _ => no_run = false,
                },
                Err(error) => tracing::debug!(%error, "a restore's target was not asked"),
            }
        }
    }

    /// What is known of the restore once its call ended in `error`; none where it may still run,
    /// and has to be asked for.
    pub async fn after(&self, error: &ApiError) -> Option<Word> {
        // It did nothing, or it did not say what it did, or it says that it will not.
        if error.never_began() || is_unadmitted(error) {
            Some(Evidence::Fenced(internal::NodeRestoreFenceOutcome::Fenced).into())
        } else if error.is_unreachable() || is_ambiguous(error) {
            None
        } else {
            self.fence().await.ok()
        }
    }

    /// Asks the target how the restore stands.
    pub async fn ask(&self, silence: &mut Silence) -> Result<Word> {
        let node = match self.incarnation().await {
            Incarnation::Callable(node) => node,
            Incarnation::Withdrawn => return Ok(Evidence::Withdrawn.into()),
            Incarnation::NotCallable | Incarnation::Unknown => return Ok(Evidence::Unclear.into()),
        };
        let silent_after = self.service.archive_settings().silent_target_after;
        let silent_after = i64::try_from(silent_after.as_millis()).unwrap_or(i64::MAX);
        let asked = Instant::now();
        match self.at(&node).status(STATUS_PATIENCE).await {
            Ok(status) => {
                silence.heard();
                Ok(Word {
                    evidence: Evidence::Status(status.state),
                    ready: status.ready.map(|ready| (node, ready)),
                })
            }
            Err(error) if error.is_unreachable() => {
                silence.missed(asked);
                let contact = contact(self.service, &node);
                Ok(if is_silent(contact, silence.unanswered(), silent_after) {
                    Evidence::Silent.into()
                } else {
                    Evidence::Unclear.into()
                })
            }
            // It spoke, and says nothing of the restore: it recovers.
            Err(error) if !error.is_final() => {
                silence.heard();
                Ok(Evidence::Unclear.into())
            }
            // It takes this replica for nobody it has to answer: that is a defect of the cell, and
            // says nothing of the restore.
            Err(error) => Err(error),
        }
    }

    /// Has the target refuse the restore, where it holds none.
    pub async fn fence(&self) -> Result<Word> {
        let node = match self.incarnation().await {
            Incarnation::Callable(node) => node,
            Incarnation::Withdrawn => return Ok(Evidence::Withdrawn.into()),
            Incarnation::NotCallable | Incarnation::Unknown => return Ok(Evidence::Unclear.into()),
        };
        let answer = self.at(&node).fence(self.pending.lease_until).await?;
        Ok(Word {
            evidence: Evidence::Fenced(answer.outcome),
            ready: answer.ready.map(|ready| (node, ready)),
        })
    }

    /// Has the target that was passed over end what it may run of the restore. It is most likely
    /// not there to hear it: then its run is found when it comes back.
    pub fn discard(&self) {
        let view = self.service.nodes().view();
        let owner = &self.active.owner;
        let node = view.incarnation(&owner.node_id, &owner.instance_uid);
        let Some(node) = node.cloned() else {
            return;
        };
        let client = Arc::clone(self.service.client());
        let (sandbox, tenancy) = (self.sandbox, self.active.tenancy.clone());
        let operation_id = self.pending.operation_id;
        tokio::spawn(async move {
            let restore = RestoreAt {
                client: &client,
                target: &node,
                sandbox,
                tenancy: &tenancy,
                operation_id,
            };
            restore.discard().await;
        });
    }

    /// Whether callers were led to the run already: what it did since is only at its node.
    pub async fn was_handed_out(&self) -> bool {
        let owner = self.service.owner();
        owner.was_handed_out(&self.sandbox, self.active).await
    }

    /// What the registry says of the target.
    pub async fn incarnation(&self) -> Incarnation {
        let registry = self.service.owner().registry();
        registry.incarnation(&self.active.owner).await
    }

    fn at<'b>(&'b self, target: &'b NodeEntry) -> RestoreAt<'b> {
        RestoreAt {
            client: self.service.client(),
            target,
            sandbox: self.sandbox,
            tenancy: &self.active.tenancy,
            operation_id: self.pending.operation_id,
        }
    }
}

/// Whether this replica hears from `node` now, or did.
pub(crate) fn contact(service: &ApiService, node: &NodeEntry) -> Contact {
    let facts = service.creator().placer().node_facts();
    match targets::fact_of(&facts, node) {
        Some(fact) if fact.live => Contact::Live,
        Some(_) => Contact::Stale,
        None => Contact::Unseen,
    }
}

/// The restore of one attempt at one node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RestoreAt<'a> {
    pub client: &'a NodeClient,
    pub target: &'a NodeEntry,
    pub sandbox: SandboxId,
    pub tenancy: &'a str,
    pub operation_id: Uuid,
}

impl RestoreAt<'_> {
    /// How the restore stands, as its node says within `patience`.
    pub async fn status(&self, patience: Duration) -> Result<internal::NodeRestoreStatus> {
        let attempt = internal::NodeRestoreAttempt {
            tenancy: self.tenancy.to_owned(),
            operation_id: self.operation_id,
        };
        self.ask("restore-status", "restore status", &attempt, patience)
            .await
    }

    /// Has the node refuse every restore of the sandbox at this tenancy or below, which it does
    /// only where it has none: else it answers how that one stands.
    pub async fn fence(&self, lease_until: i64) -> Result<internal::NodeRestoreFenceAnswer> {
        let fence = internal::NodeRestoreFence {
            tenancy: self.tenancy.to_owned(),
            operation_id: self.operation_id,
            lease_until,
        };
        self.ask("fence-restore", "restore fence", &fence, NODE_CALL)
            .await
    }

    /// Has the node end the run of the attempt, where it holds one: its anchor moved on. Nothing
    /// waits for it: a run it misses ends at the obsolete-run check.
    pub async fn discard(&self) {
        let run = ExecutionId::resume_execution(OperationId::from_uuid(self.operation_id));
        match discard_run(
            self.client,
            self.target,
            self.sandbox,
            self.tenancy,
            run.uuid(),
        )
        .await
        {
            Ok(outcome) => {
                tracing::debug!(sandbox = %self.sandbox, ?outcome, "a reverted target's run");
            }
            Err(error) => {
                tracing::info!(sandbox = %self.sandbox, %error, "a reverted target's run was not discarded");
            }
        }
    }

    async fn ask<T: Validated + DeserializeOwned>(
        &self,
        verb: &'static str,
        what: &'static str,
        body: &impl Serialize,
        patience: Duration,
    ) -> Result<T> {
        let body = encode(what, body)?;
        ask(self.client, self.target, self.sandbox, verb, body, patience).await
    }
}

/// Whether the target did not let this replica in: then it did nothing.
fn is_unadmitted(error: &ApiError) -> bool {
    matches!(
        error.peer_code(),
        Some(InternalErrorCode::Unauthenticated | InternalErrorCode::Forbidden)
    )
}

/// Whether the target answered without saying what became of the restore.
fn is_ambiguous(error: &ApiError) -> bool {
    matches!(
        error.peer_code(),
        Some(
            InternalErrorCode::OperationOutcomeAmbiguous
                | InternalErrorCode::CreateOutcomeAmbiguous
                | InternalErrorCode::Internal
        )
    )
}

/// Has `target` end the run of `sandbox` that `tenancy` and `execution` name, and no other.
pub(crate) async fn discard_run(
    client: &NodeClient,
    target: &NodeEntry,
    sandbox: SandboxId,
    tenancy: &str,
    execution: Uuid,
) -> Result<internal::NodeDiscardRunOutcome> {
    let run = internal::NodeDiscardRunRequest {
        instance_uid: target.instance,
        tenancy: tenancy.to_owned(),
        execution_id: execution,
    };
    let body = encode("run discard", &run)?;
    let verb = "discard-superseded-run";
    let answer: internal::NodeDiscardRunAnswer =
        ask(client, target, sandbox, verb, body, NODE_CALL).await?;
    Ok(answer.outcome)
}

/// Whether a restore may still read `artifact`: `anchor` names it.
fn names(anchor: &SandboxAnchor, artifact: &str) -> bool {
    match anchor {
        SandboxAnchor::ActiveAnchor(active) => {
            let pending = active.pending.as_ref().map(|p| &p.artifact_id);
            let replica = active.replica.as_ref().map(|r| &r.artifact_id);
            [pending, replica]
                .into_iter()
                .flatten()
                .any(|named| named == artifact)
        }
        SandboxAnchor::ArchivedAnchor(archived) => archived.artifact_id == artifact,
        SandboxAnchor::DeletedAnchor(_) => false,
    }
}

impl ApiService {
    /// Whether a node that handed `sandbox` over has to keep the checkpoint `artifact`: a node that
    /// is given the sandbox next may find it nowhere else.
    pub async fn copy_needed(&self, sandbox: &SandboxId, artifact: &str) -> Result<bool> {
        let anchor = self.store().anchor(sandbox).await?;
        Ok(anchor.is_some_and(|anchor| names(&anchor, artifact)))
    }
}

async fn ask<T: Validated + DeserializeOwned>(
    client: &NodeClient,
    target: &NodeEntry,
    sandbox: SandboxId,
    verb: &'static str,
    body: Vec<u8>,
    patience: Duration,
) -> Result<T> {
    let path = InternalPath::new("/internal/v1/sandboxes")
        .segment(sandbox)
        .verb(verb);
    let reply = client
        .send(target, Method::POST, &path, Some(body), patience)
        .await?;
    if !reply.status.is_success() {
        return Err(refusal_of(target.peer(), &reply));
    }
    decode_reply(target.peer(), &reply)
}

#[cfg(test)]
#[path = "restores.test.rs"]
mod tests;
