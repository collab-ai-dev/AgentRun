//! The resume of an archived sandbox.
//!
//! Any node may run it, so its anchor is written before one is asked: it names the target, the
//! tenancy, the attempt and its lease, and whoever finds it can go on from there. The steps belong
//! to no caller. One task per sandbox and replica drives them, every resume of the sandbox waits
//! for that task as long as it has time, and a caller that leaves stops nothing.
//!
//! A drive looks at the anchor and does the next thing:
//!
//! | The anchor | The drive |
//! |---|---|
//! | archived | writes the next target on it, then sends that one the restore |
//! | a pending restore, its own or another's | settles it by what its target says ([`settle`]) |
//! | anything else | is done: its callers look for the sandbox again |
//!
//! | A crash, or a lost answer, after | Leaves | Who goes on |
//! |---|---|---|
//! | the target was written | a target that was never asked | the next resume: it fences the target once the attempt is old enough, and takes the next one |
//! | the target took the restore on | a restore that ends without a reader | the next resume waits for it; the admin worker confirms it |
//! | the target runs the sandbox | a pending anchor and a run | the same |
//! | the target refused | a pending anchor and no run | the next resume: the target says that it failed |
//! | the target was taken back | the archive, one tenancy up | the next resume |
//!
//! No restore is sent before the anchor names it, and no target is given up before it can start
//! nothing any more or is lost. A lost one may still hold a run: that run has a tenancy the anchor
//! has left, so it can commit nothing, and it is ended as soon as its node answers.

use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::planner::{Start, StartAnswer, TARGETS};
use agentrun_cp_rules::settle::{Attempt, Contact, Evidence, SettleAction, settle};
use agentrun_error::PublicCode;
use agentrun_identity::{ExecutionId, NodeId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    self as internal, ActiveAnchor, AnchorCommand, ArchivedAnchor, InternalErrorCode,
    NodeResumeReady, SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use http::{Method, StatusCode};
use tokio::time::Instant;

use crate::config::ArchiveSettings;
use crate::convert;
use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, Doubt, LostTarget, SettleLabel};
use crate::nodes::{self, NodeAnswer, NodeEntry};
use crate::owner::{Asked, Unresolved, ask, restoring, unresolved};
use crate::policy::TenantCaller;
use crate::registry::Incarnation;
use crate::restores::{Awaited, RestorePolicy, Silence, Word, contact};
use crate::service::{
    ApiService, Reply, archived_room, check_archived_size, request_uuid, uuid_of,
};
use crate::sources::{self, HeldFor};
use crate::store::encode;
use crate::targets::{self, Memory, Restore, Room};

/// The sandboxes one replica resumes from their archives at a time. A task is small; what waits
/// behind it (a restore on a node, an open request) is not.
pub const DRIVES_MAX: usize = 1_024;

/// The first and the longest pause between two questions about one restore.
const LOOKS: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(1));

/// How often a drive that waits for its restore looks whether the target still speaks.
const WATCH: Duration = Duration::from_secs(2);

/// How often a write that the store does not take is sent again, once nobody waits for it.
const WRITE_AGAIN: Duration = Duration::from_secs(1);

/// What became of the sandbox, as each caller of its drive hears it.
#[derive(Clone, Debug)]
pub(crate) enum Driven {
    /// A node runs it.
    Ready(Arc<Restored>),
    /// Its anchor says something else by now: where it is has to be looked up.
    Moved,
    Failed(Arc<ApiError>),
}

/// A sandbox that a node runs again.
#[derive(Debug)]
pub(crate) struct Restored {
    record: internal::NodeSandboxRecord,
    endpoint: String,
    /// The attempt that restored it.
    attempt: Uuid,
    replayed: bool,
}

/// What a drive does next.
enum Step {
    Ready(Arc<Restored>),
    /// The anchor is this one now.
    At(Box<SandboxAnchor>),
    /// The anchor moved: it is read again.
    Look,
}

/// How the call that carries a restore ended.
enum Sent {
    Answered(Box<Result<NodeAnswer<NodeResumeReady>>>),
    /// Its target is lost, or says without it how the restore ended.
    Overtaken(Box<Word>),
}

/// Pauses that double, up to a second.
struct Pauses(Duration);

impl Pauses {
    fn new() -> Self {
        Pauses(LOOKS.0)
    }

    async fn wait(&mut self) {
        tokio::time::sleep(agentrun_fact_wire::follow::spread(self.0, 0.25)).await;
        self.0 = (self.0 * 2).min(LOOKS.1);
    }
}

/// A resume of one caller, on its way to a drive.
pub(crate) struct Resume<'a> {
    pub caller: &'a TenantCaller,
    pub sandbox: SandboxId,
    pub operation: OperationId,
    pub request: &'a public::ResumeRequest,
    pub body: &'a internal::NodeResumeRequest,
    /// How long its caller waits.
    pub until: Instant,
}

impl ApiService {
    /// The archived resumes under way in this replica.
    pub fn resumes_under_way(&self) -> usize {
        self.resumes().in_flight()
    }

    /// Has the sandbox restored whose anchor `found` is archived, or names a pending restore, and
    /// answers its caller. `None` where it is somewhere else by now.
    pub(crate) async fn restore_archived(
        self: &Arc<Self>,
        resume: &Resume<'_>,
        found: SandboxAnchor,
    ) -> Result<Option<Reply<public::Sandbox>>> {
        let (spec, mode) = match &found {
            SandboxAnchor::ArchivedAnchor(archive) => (&archive.restore_spec, archive.resume_mode),
            SandboxAnchor::ActiveAnchor(ActiveAnchor {
                pending: Some(pending),
                restore_spec,
                ..
            }) => (restore_spec, pending.resume_mode),
            _ => return Ok(None),
        };
        // A size that the sandbox does not take is its own caller's to hear of, and no other's.
        let request = resume.request;
        check_archived_size(spec, mode, request.vcpus, request.mem_mib)?;

        let (driven, leader) = self.resumes().attend(resume.sandbox);
        match leader {
            None => API_METRICS.resumes_joined_total.inc(),
            Some(_) if self.resumes().in_flight() > DRIVES_MAX => {
                return Err(ApiError::refused(
                    PublicCode::CapacityUnavailable,
                    "the replica resumes as many archived sandboxes as it may",
                )
                .with_retry_after(Duration::from_secs(1)));
            }
            Some(leader) => {
                let drive = Drive::of(self, resume);
                tokio::spawn(agentrun_telemetry::with_request_id(
                    agentrun_telemetry::request_id_or_new(),
                    async move {
                        leader.complete(drive.run(found).await);
                    },
                ));
            }
        }
        let restored = match tokio::time::timeout_at(resume.until, driven).await {
            // It goes on, and so it does where its task went away: the anchor says how far it is.
            Err(_) | Ok(None) => return Err(restoring()),
            Ok(Some(Driven::Moved)) => return Ok(None),
            Ok(Some(Driven::Failed(error))) => return Err(error.for_another()),
            Ok(Some(Driven::Ready(restored))) => restored,
        };
        let own = resume.sent(&restored);
        if request.restart_application == Some(true) && !own {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "another resume started the sandbox, and its application was not replaced",
            ));
        }
        let record = self
            .resize_after_resume(
                resume.caller,
                resume.sandbox,
                resume.operation,
                request,
                restored.record.clone(),
            )
            .await?;
        Ok(Some(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, Some(&restored.endpoint))?,
            replayed: own && restored.replayed,
        }))
    }
}

impl Resume<'_> {
    /// Whether this resume sent the restore that made `restored`.
    fn sent(&self, restored: &Restored) -> bool {
        let tenancy = restored.record.tenancy.parse().ok();
        tenancy.is_some_and(|tenancy| {
            uuid_of(OperationId::resume_attempt(self.operation, tenancy)) == restored.attempt
        })
    }
}

/// The resume of one archived sandbox, for all who wait for it.
struct Drive {
    service: Arc<ApiService>,
    caller: TenantCaller,
    sandbox: SandboxId,
    /// The request its restores are sent for: that of its first caller.
    operation: OperationId,
    body: internal::NodeResumeRequest,
    settings: ArchiveSettings,
    until: Instant,
    /// The incarnations that refused the sandbox, or were passed over.
    tried: Vec<Uuid>,
    /// What the last one that refused it said.
    refusal: Option<ApiError>,
    /// The attempts this drive wrote.
    own: Vec<Uuid>,
    /// The checkpoint, with the archive it was read for.
    checkpoint: Option<(String, Checkpoint)>,
    /// The tenancy of the archive whose resume the store refused: a move may own it.
    held_back: Option<String>,
}

#[derive(Clone)]
struct Checkpoint {
    record: Arc<internal::InternalArtifactRecord>,
    source: internal::AuthorizedArtifactDescriptor,
}

impl Checkpoint {
    /// The nodes that hold it, where no origin does.
    fn holders(&self) -> Option<&[internal::PeerHolder]> {
        let held = self.source.held.as_ref()?;
        Some(&held.holders)
    }
}

/// The restore that a drive is about to assign.
struct Next {
    attempt: OperationId,
    tenancy: u64,
    lease_until: i64,
}

impl Drive {
    fn of(service: &Arc<ApiService>, resume: &Resume<'_>) -> Self {
        let settings = service.archive_settings();
        let body = resume.body.clone();
        Drive {
            service: Arc::clone(service),
            caller: resume.caller.clone(),
            sandbox: resume.sandbox,
            operation: resume.operation,
            until: Instant::now() + settings.restore_lease.max(deadline_of(&body)),
            body,
            settings,
            tried: Vec::new(),
            refusal: None,
            own: Vec::new(),
            checkpoint: None,
            held_back: None,
        }
    }

    async fn run(mut self, found: SandboxAnchor) -> Driven {
        let mut anchor = found;
        let mut pauses = Pauses::new();
        let failed = |error| Driven::Failed(Arc::new(error));
        loop {
            let step = match &anchor {
                SandboxAnchor::ArchivedAnchor(archive) => self.start(archive).await,
                SandboxAnchor::ActiveAnchor(active) if active.pending.is_some() => {
                    self.settle(active, None).await
                }
                _ => return Driven::Moved,
            };
            anchor = match step {
                Ok(Step::Ready(restored)) => return Driven::Ready(restored),
                Ok(Step::At(next)) => *next,
                Ok(Step::Look) => {
                    pauses.wait().await;
                    match self.service.store().anchor(&self.sandbox).await {
                        Ok(Some(next)) => next,
                        Ok(None) => return Driven::Moved,
                        Err(error) => return failed(error),
                    }
                }
                Err(error) => {
                    tracing::info!(sandbox = %self.sandbox, %error, "an archived resume ended without a run");
                    return failed(error);
                }
            };
            if Instant::now() >= self.until {
                return failed(restoring());
            }
        }
    }

    /// Writes the next target on the anchor of `archive`, and sends it the restore.
    async fn start(&mut self, archive: &ArchivedAnchor) -> Result<Step> {
        if self.tried.len() >= TARGETS {
            return Err(self.spent());
        }
        if self.held_back.as_ref() == Some(&archive.tenancy) {
            if let Some(handoff) = self.handoff().await? {
                // The archive is a move's last copy: the move gives it its next target.
                let service = Arc::clone(&self.service);
                tokio::spawn(async move {
                    if let Err(error) = service.advance_migration(handoff.migration_id).await {
                        tracing::debug!(%error, "a resume waits for a move that did not advance");
                    }
                });
                return Ok(Step::Look);
            }
            self.held_back = None;
        }
        let checkpoint = self.checkpoint(archive).await?;
        let start = self.start_of(archive, &checkpoint)?;
        let target = self.target(&start, archive, &checkpoint)?;
        let next = self.next_of(archive)?;
        let source = sources::told(&checkpoint.source, &target);
        if let Some(held) = &source.held {
            // Its nodes alone have the checkpoint. It is brought to the target before the anchor
            // names that one: what cannot be brought leaves nothing to take back.
            let restore = HeldFor {
                operation: uuid_of(next.attempt),
                sandbox: self.sandbox,
                tenancy: &next.tenancy.to_string(),
                until: next.lease_until,
            };
            let client = self.service.client();
            let brought = sources::hold(client, &target, held, restore, nodes::VM_WORK).await;
            if let Err(error) = brought {
                tracing::info!(sandbox = %self.sandbox, node = %target.node_id, %error,
                    "a target did not get the checkpoint from the nodes that hold it");
                self.tried.push(target.instance);
                self.refusal = Some(error);
                return Ok(Step::Look);
            }
        }
        let node = targets::key_of(&target);
        let placer = Arc::clone(self.service.creator().placer());
        placer.start_sent(&start, &node);
        let planned = self.write_target(archive, source, &target, &next).await;
        let (active, restore) = match planned {
            Ok(Some(written)) => written,
            Ok(None) => {
                placer.start_answered(&start, &node, StartAnswer::NotSent);
                self.held_back = Some(archive.tenancy.clone());
                return Ok(Step::Look);
            }
            Err(error) => {
                placer.start_answered(&start, &node, StartAnswer::NotSent);
                return Err(error);
            }
        };
        let sent = self.send(&target, &active, restore).await;
        let said = match &sent {
            Sent::Answered(answered) => targets::said(answered),
            Sent::Overtaken(word) if word.ready.is_some() => StartAnswer::Started,
            Sent::Overtaken(_) => StartAnswer::Unanswered,
        };
        placer.start_answered(&start, &node, said);
        let word = match sent {
            Sent::Answered(answered) => match *answered {
                Ok(answer) => {
                    return Ok(self.ready(&active, &target, answer.body, answer.replayed));
                }
                Err(error) => {
                    // It did nothing, or it did not say what it did, or it says that it will not.
                    let word = if error.never_began() || is_unadmitted(&error) {
                        Some(Evidence::Fenced(internal::NodeRestoreFenceOutcome::Fenced).into())
                    } else if error.is_unreachable() || is_ambiguous(&error) {
                        None
                    } else {
                        match self.awaited(&active) {
                            Some(restore) => restore.fence().await.ok(),
                            None => None,
                        }
                    };
                    self.refusal = Some(error);
                    word
                }
            },
            Sent::Overtaken(word) => Some(*word),
        };
        self.settle(&active, word).await
    }

    /// The attempt that follows `archive`: each has a tenancy, and with it an identity, of its own.
    fn next_of(&self, archive: &ArchivedAnchor) -> Result<Next> {
        let number = || ApiError::refused(PublicCode::Internal, "the tenancy is not a number");
        let left: u64 = archive.tenancy.parse().map_err(|_| number())?;
        let tenancy = left.checked_add(1).ok_or_else(number)?;
        let now = self.service.clock().unix_ms();
        let lease = u64::try_from(self.settings.restore_lease.as_millis()).unwrap_or(u64::MAX);
        Ok(Next {
            attempt: OperationId::resume_attempt(self.operation, tenancy),
            tenancy,
            lease_until: i64::try_from(now.saturating_add(lease)).unwrap_or(i64::MAX),
        })
    }

    /// Names `target` on the anchor of `archive`; answers the pending anchor and the restore to
    /// send. `None` where the store no longer lets go of this archive.
    async fn write_target(
        &mut self,
        archive: &ArchivedAnchor,
        source: internal::AuthorizedArtifactDescriptor,
        target: &NodeEntry,
        next: &Next,
    ) -> Result<Option<(ActiveAnchor, Vec<u8>)>> {
        let (attempt, lease_until) = (next.attempt, next.lease_until);
        let policy = RestorePolicy::of(&self.caller.policy);
        let restore = internal::NodeRestoreRequest {
            restart_application: self.body.restart_application,
            request_id: request_uuid(),
            operation_id: uuid_of(attempt),
            operation_digest: self.body.operation_digest.clone(),
            tenant_id: self.caller.tenant.to_string(),
            tenancy: next.tenancy.to_string(),
            instance_uid: target.instance,
            execution_id: ExecutionId::resume_execution(attempt).uuid(),
            resume_mode: archive.resume_mode,
            source,
            restore_spec: self.sized(&archive.restore_spec, archive.resume_mode)?,
            virt: self.caller.policy.virt,
            remote_memory: self.body.remote_memory.clone(),
            rootfs: self.body.rootfs.clone(),
            lease_expires_at: lease_until,
            expires_at: archive.expires_at,
            archive_after_secs: policy.archive_after_secs,
            network_authority: self.body.network_authority.clone(),
            archive_target: policy.archive_target,
            replica_period_secs: policy.replica_period_secs,
            diagnostics: None,
            expiry: None,
            activation: None,
        };
        // Whatever can be refused for a known reason is refused before the anchor moves.
        let restore = encode("restore", &restore)?;
        let command = AnchorCommand::ResumeAnchorCommand(internal::ResumeAnchorCommand {
            command: internal::resume_anchor_command::Command::Resume,
            expect_artifact_id: archive.artifact_id.clone(),
            expect_tenancy: archive.tenancy.clone(),
            target: sources::key_of(target),
            operation_id: uuid_of(attempt),
            lease_until,
            replica_of: None,
        });
        match self.service.anchor_write(self.sandbox, &command).await {
            Ok(internal::AnchorWrite {
                anchor: SandboxAnchor::ActiveAnchor(active),
                ..
            }) => {
                self.own.push(uuid_of(attempt));
                Ok(Some((active, restore)))
            }
            Ok(_) => Ok(None),
            Err(error) if moved(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Sends `target` the restore of `active`, and waits for its answer as long as the target can
    /// still be there.
    async fn send(&self, target: &Arc<NodeEntry>, active: &ActiveAnchor, restore: Vec<u8>) -> Sent {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(self.sandbox)
            .verb("restore");
        let deadline = deadline_of(&self.body);
        let call = self.service.client().verb::<NodeResumeReady>(
            target,
            Method::POST,
            &path,
            Some(restore),
            deadline,
        );
        tokio::pin!(call);
        let mut silence = Silence::default();
        let mut no_run = false;
        let Some(restore) = self.awaited(active) else {
            return Sent::Answered(Box::new(call.await));
        };
        loop {
            tokio::select! {
                answered = &mut call => return Sent::Answered(Box::new(answered)),
                () = tokio::time::sleep(WATCH) => {}
            }
            if contact(&self.service, target) == Contact::Live {
                silence.heard();
            }
            // The answer may never come, though the target is there: a kill ended the restore, or
            // the call was lost on its way. The target is asked beside it.
            let word = tokio::select! {
                answered = &mut call => return Sent::Answered(Box::new(answered)),
                word = restore.ask(&mut silence) => word,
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

    /// Follows the pending restore of `active` to its end, from what is `known` of it.
    async fn settle(&mut self, active: &ActiveAnchor, mut known: Option<Word>) -> Result<Step> {
        let service = Arc::clone(&self.service);
        let Some(restore) = Awaited::of(&service, self.sandbox, active) else {
            return Ok(Step::Look);
        };
        let pending = restore.pending;
        let own = self.own.contains(&pending.operation_id);
        let fence_after = i64::try_from(self.settings.fence_after.as_millis()).unwrap_or(i64::MAX);
        let mut silence = Silence::default();
        let mut pauses = Pauses::new();
        let mut of_migration = None;
        loop {
            let word = match known.take() {
                Some(word) => word,
                // Of a node that it may not call, this replica learns nothing however long it asks.
                None if matches!(restore.incarnation().await, Incarnation::NotCallable) => {
                    return Err(unresolved(Unresolved::OwnerUnavailable(Doubt::NotAdmitted)));
                }
                None => restore.ask(&mut silence).await?,
            };
            let evidence = word.evidence;
            let now = i64::try_from(self.service.clock().unix_ms()).unwrap_or(i64::MAX);
            let mut attempt = Attempt {
                age_ms: now.saturating_sub(pending.assigned_at),
                lease_over: now >= pending.lease_until,
                of_migration: false,
                answered: evidence == Evidence::Silent && restore.was_handed_out().await,
            };
            let mut action = settle(evidence, attempt, fence_after);
            // A move's restore is only waited for: to take it back is the move's own business.
            if !own && !matches!(action, SettleAction::Confirm | SettleAction::Wait) {
                attempt.of_migration = match of_migration {
                    Some(known) => known,
                    None => match self.handoff().await {
                        Ok(handoff) => *of_migration.insert(handoff.is_some()),
                        // Not known is not no: it is asked again.
                        Err(_) => true,
                    },
                };
                action = settle(evidence, attempt, fence_after);
            }
            API_METRICS
                .resume_settle_total
                .with(SettleLabel::of(action))
                .inc();
            match action {
                SettleAction::Confirm => return self.confirmed(active, word).await,
                SettleAction::Revert => {
                    // What another resume sent, or did not send, says little of the node: it is
                    // asked again where no other is left.
                    if own {
                        self.tried.push(active.owner.instance_uid);
                    }
                    return self.revert(active).await;
                }
                SettleAction::PassOver => {
                    let lost = LostTarget::of(evidence);
                    API_METRICS
                        .restore_targets_passed_over_total
                        .with(lost)
                        .inc();
                    tracing::warn!(
                        sandbox = %self.sandbox, node = %active.owner.node_id, tenancy = %active.tenancy,
                        why = ?lost, "a restore's target is lost: the sandbox goes back to its archive",
                    );
                    self.tried.push(active.owner.instance_uid);
                    let step = self.revert(active).await?;
                    restore.discard();
                    return Ok(step);
                }
                SettleAction::Fence => {
                    let asked = Instant::now();
                    match restore.fence().await {
                        Ok(word) => {
                            known = Some(word);
                            continue;
                        }
                        Err(error) if error.is_final() => return Err(error),
                        Err(error) if error.is_unreachable() => silence.missed(asked),
                        Err(_) => silence.heard(),
                    }
                }
                SettleAction::Wait if evidence == Evidence::Silent && !attempt.of_migration => {
                    // It was handed out, and what it did since is only there.
                    return Err(unresolved(Unresolved::OwnerUnavailable(Doubt::OwnerSilent)));
                }
                SettleAction::Wait => {}
            }
            if Instant::now() >= self.until {
                return Err(restoring());
            }
            pauses.wait().await;
            // Who else may settle it: a move's driver, or the admin worker.
            if attempt.of_migration || evidence == Evidence::Unclear {
                match self.service.store().anchor(&self.sandbox).await {
                    Ok(Some(SandboxAnchor::ActiveAnchor(now))) if is_same(&now, active) => {}
                    Ok(Some(now)) => return Ok(Step::At(Box::new(now))),
                    Ok(None) => return Ok(Step::Look),
                    // The target is asked again all the same.
                    Err(_) => {}
                }
            }
        }
    }

    /// The restore of `active` runs.
    async fn confirmed(&mut self, active: &ActiveAnchor, word: Word) -> Result<Step> {
        let (Some((node, ready)), Some(pending)) = (word.ready, &active.pending) else {
            return Ok(Step::Look);
        };
        if self.own.contains(&pending.operation_id) {
            return Ok(self.ready(active, &node, ready, false));
        }
        // Somebody else sent it, and knows alone at what size: its node's record says so.
        let asked = ask(self.service.client(), &node, &self.sandbox, nodes::FAST).await;
        let Asked::Holds(record) = asked else {
            return Ok(Step::Look);
        };
        let record = Arc::unwrap_or_clone(record);
        Ok(self.runs(active, &node, record, ready.data_plane.endpoint, false))
    }

    /// What the ready answer of this drive's own restore says of the sandbox.
    fn ready(
        &self,
        active: &ActiveAnchor,
        node: &NodeEntry,
        ready: NodeResumeReady,
        replayed: bool,
    ) -> Step {
        let now = i64::try_from(self.service.clock().unix_ms()).unwrap_or(i64::MAX);
        let mode = ready.resume_mode;
        // The restore was sent at this size, so it was one that could be worked out.
        let spec = self.sized(&active.restore_spec, mode);
        let spec = spec.unwrap_or_else(|_| active.restore_spec.clone());
        let policy = RestorePolicy::of(&self.caller.policy);
        let record = convert::restored(active, spec, &ready, policy.replica_period_secs, now);
        self.runs(active, node, record, ready.data_plane.endpoint, replayed)
    }

    /// The sandbox runs at `node`: this replica's hints say so, and the anchor will. Nobody waits
    /// for that.
    fn runs(
        &self,
        active: &ActiveAnchor,
        node: &NodeEntry,
        record: internal::NodeSandboxRecord,
        endpoint: String,
        replayed: bool,
    ) -> Step {
        let Some(attempt) = active.pending.as_ref().map(|pending| pending.operation_id) else {
            return Step::Look;
        };
        self.service.owner().publish(node, &record);
        let confirm = AnchorCommand::ConfirmAnchorCommand(internal::ConfirmAnchorCommand {
            command: internal::confirm_anchor_command::Command::Confirm,
            owner: active.owner.clone(),
            tenancy: active.tenancy.clone(),
            operation_id: attempt,
        });
        let (service, sandbox) = (Arc::clone(&self.service), self.sandbox);
        tokio::spawn(async move {
            while let Err(error) = service.anchor_write(sandbox, &confirm).await {
                if error.is_final() {
                    // A move confirms its own restore; a kill may have been faster.
                    tracing::debug!(%sandbox, %error, "the anchor of a run was not confirmed");
                    return;
                }
                tokio::time::sleep(WRITE_AGAIN).await;
            }
        });
        Step::Ready(Arc::new(Restored {
            record,
            endpoint,
            attempt,
            replayed,
        }))
    }

    /// Takes the assignment of `active` back: the sandbox is archived again, at the tenancy it
    /// reached.
    async fn revert(&self, active: &ActiveAnchor) -> Result<Step> {
        let Some(pending) = &active.pending else {
            return Ok(Step::Look);
        };
        let command = AnchorCommand::RevertAnchorCommand(internal::RevertAnchorCommand {
            command: internal::revert_anchor_command::Command::Revert,
            owner: active.owner.clone(),
            tenancy: active.tenancy.clone(),
            operation_id: pending.operation_id,
        });
        loop {
            match self.service.anchor_write(self.sandbox, &command).await {
                Ok(written) => return Ok(Step::At(Box::new(written.anchor))),
                Err(error) if error.is_final() => return Ok(Step::Look),
                Err(error) if Instant::now() >= self.until => return Err(error),
                Err(_) => tokio::time::sleep(WRITE_AGAIN).await,
            }
        }
    }

    fn awaited<'a>(&'a self, active: &'a ActiveAnchor) -> Option<Awaited<'a>> {
        Awaited::of(&self.service, self.sandbox, active)
    }

    /// The move that owns the sandbox's anchor, if one does.
    async fn handoff(&self) -> Result<Option<internal::HandoffRecovery>> {
        let path = InternalPath::new("/internal/v1/handoffs").segment(self.sandbox);
        self.service.store().find(&path).await
    }

    /// What the drive ends with once it tried its targets.
    fn spent(&mut self) -> ApiError {
        self.refusal.take().unwrap_or_else(|| {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                "no node restored the sandbox",
            )
        })
    }

    /// The checkpoint `archive` names, as the store holds it.
    async fn checkpoint(&mut self, archive: &ArchivedAnchor) -> Result<Checkpoint> {
        if let Some((artifact, checkpoint)) = &self.checkpoint
            && *artifact == archive.artifact_id
        {
            return Ok(checkpoint.clone());
        }
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(&archive.artifact_id)
            .query("reader", self.caller.tenant);
        let record: internal::InternalArtifactRecord = (self.service.store().find(&path).await?)
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::ArtifactUnavailable,
                    "the sandbox's archive is not held by the cell",
                )
            })?;
        if record.manifest_digest.as_deref() != Some(archive.manifest_digest.as_str()) {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the archive's checkpoint is not the one the anchor names",
            ));
        }
        let source = sources::source_of(&record, None, &self.service.nodes().view());
        let mut source = source.ok_or_else(|| {
            ApiError::refused(
                PublicCode::ArtifactUnavailable,
                "the sandbox's archive is not ready",
            )
        })?;
        if let Some(held) = &mut source.held {
            held.holders = self.there(std::mem::take(&mut held.holders)).await?;
        }
        let checkpoint = Checkpoint {
            record: Arc::new(record),
            source,
        };
        self.checkpoint = Some((archive.artifact_id.clone(), checkpoint.clone()));
        Ok(checkpoint)
    }

    /// Those of `holders` that a restore can read from. A holder that started again has its files
    /// still, under another incarnation. Where all are gone for good the archive is too; one that
    /// this replica may only not call is worth a repeat.
    async fn there(&self, holders: Vec<internal::PeerHolder>) -> Result<Vec<internal::PeerHolder>> {
        let registry = self.service.owner().registry();
        let mut there = Vec::with_capacity(holders.len());
        let mut unsure = None;
        for holder in holders {
            match registry.incarnation(&holder.instance).await {
                Incarnation::Callable(_) => there.push(holder),
                Incarnation::Withdrawn => match registry.newest(&holder.instance.node_id) {
                    Some(Incarnation::Callable(node)) => {
                        let view = self.service.nodes().view();
                        there.push(sources::peer_holder(&view, &sources::key_of(&node)));
                    }
                    Some(_) => unsure = Some(Doubt::NotAdmitted),
                    None => {}
                },
                Incarnation::NotCallable => unsure = Some(Doubt::NotAdmitted),
                Incarnation::Unknown => unsure = Some(Doubt::OwnerNotInTable),
            }
        }
        match unsure {
            _ if !there.is_empty() => Ok(there),
            Some(doubt) => Err(unresolved(Unresolved::OwnerUnavailable(doubt))),
            None => Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the sandbox's checkpoint is lost: the nodes that held it are gone",
            )),
        }
    }

    /// The specification of the start: a cold boot boots at the size the resume names, with the
    /// limits its class gives those vCPUs; a memory restore restores at the paused size and is
    /// resized after.
    fn sized(
        &self,
        paused: &internal::SandboxRestoreSpec,
        mode: internal::ResumeMode,
    ) -> Result<internal::SandboxRestoreSpec> {
        let mut spec = paused.clone();
        if mode != internal::ResumeMode::ColdBoot {
            return Ok(spec);
        }
        let (vcpus, mem_mib) = (self.body.vcpus, self.body.mem_mib);
        if check_archived_size(&spec, mode, vcpus, mem_mib)? {
            if let Some(vcpus) = vcpus {
                spec.limits = self.service.creator().resized_limits(
                    &spec.class,
                    &spec.limits,
                    spec.resources.vcpus,
                    vcpus,
                )?;
                spec.resources.vcpus = vcpus;
            }
            if let Some(mem_mib) = mem_mib {
                spec.resources.mem_mib = mem_mib;
            }
        }
        Ok(spec)
    }

    /// What the placement step plans the start of `archive` by.
    fn start_of(&self, archive: &ArchivedAnchor, checkpoint: &Checkpoint) -> Result<Start> {
        let spec = &archive.restore_spec;
        let (vcpus, mem_mib) = archived_room(
            &spec.resources,
            archive.resume_mode,
            self.body.vcpus,
            self.body.mem_mib,
        );
        let start = Restore {
            operation: self.operation,
            room: Room {
                vcpus,
                mem_mib,
                disk_mib: spec.resources.disk_mib,
            },
            virt: crate::policy::virt_of(&self.caller.policy),
            template_ref: &spec.template_ref,
            mounts: spec.mounts.as_deref().unwrap_or_default(),
            network: &spec.effective_network.required_capabilities,
            rootfs: &self.body.rootfs,
            remote_memory: &self.body.remote_memory,
            // A start from the disk alone takes a node of any class.
            memory: (archive.resume_mode == internal::ResumeMode::MemoryRestore)
                .then(|| Memory::of_checkpoint(&spec.cpu_template, &checkpoint.record)),
        }
        .start()?;
        Ok(match NodeId::parse(&archive.source.node_id) {
            Ok(source) => start.from_node(source),
            Err(_) => start,
        })
    }

    /// The best node for the start that this drive has not tried. The one that an earlier resume
    /// took the sandbox back from is the last to be asked, not never: it may have been full, and it
    /// may be the only one. A node that holds a checkpoint which no origin has comes first: the
    /// others import it, for which they need a way to the holders.
    fn target(
        &mut self,
        start: &Start,
        archive: &ArchivedAnchor,
        checkpoint: &Checkpoint,
    ) -> Result<Arc<NodeEntry>> {
        let placer = self.service.creator().placer().as_ref();
        let view = self.service.nodes().view();
        let reverted = archive.reverted_owner.as_ref();
        let holders = checkpoint.holders();
        let holds = |node: &NodeEntry| {
            let mut holders = holders.unwrap_or_default().iter();
            holders.any(|holder| sources::is_holder(&holder.instance, node))
        };
        let plan = |also_reverted: bool, only_holders: bool| {
            let targets = targets::targets(placer, &view, start, |node| {
                let fits = match holders {
                    Some(_) => holds(node) || (!only_holders && node.peer.is_some()),
                    None => true,
                };
                fits && !self.tried.contains(&node.instance)
                    && (also_reverted
                        || reverted.is_none_or(|owner| owner.instance_uid != node.instance))
            });
            targets.into_iter().next()
        };
        let target = [(false, true), (false, false), (true, true), (true, false)]
            .into_iter()
            .filter(|(_, only_holders)| !only_holders || holders.is_some())
            .find_map(|(also_reverted, only_holders)| plan(also_reverted, only_holders));
        if let Some(target) = target {
            return Ok(target);
        }
        let virt = crate::policy::virt_of(&self.caller.policy);
        Err(match self.refusal.take() {
            Some(refusal) => refusal,
            None => targets::no_target(&placer.node_facts(), virt),
        })
    }
}

/// How long a target has for a restore. One that replaces the application waits for its readiness
/// too.
fn deadline_of(body: &internal::NodeResumeRequest) -> Duration {
    if body.restart_application == Some(true) {
        nodes::RESUME_RESTARTING
    } else {
        nodes::VM_WORK
    }
}

/// Whether two reads show the same assignment.
fn is_same(one: &ActiveAnchor, other: &ActiveAnchor) -> bool {
    let attempt = |anchor: &ActiveAnchor| anchor.pending.as_ref().map(|p| p.operation_id);
    one.tenancy == other.tenancy && attempt(one) == attempt(other)
}

/// Whether the store refused a write because the anchor is another one by now.
fn moved(error: &ApiError) -> bool {
    matches!(
        error.peer_code(),
        Some(InternalErrorCode::AnchorSuperseded | InternalErrorCode::Gone)
    )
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
