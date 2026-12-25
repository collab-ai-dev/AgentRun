//! The handoff of a sandbox: from its source's commit to its run on another node.
//!
//! The guest runs nowhere in between, so each call made then is one the guest stands still for.
//! The replica that the source commits at makes three, and nothing else before the guest runs: the
//! target holds the closure, the store archives the sandbox and names the target in one
//! transaction, the target restores it. Every one of them may be sent again.
//!
//! From the commit on the steps belong to no caller. One task per handoff and replica drives them,
//! whoever asks for an advance waits for that task, and a caller that leaves stops nothing. A drive
//! looks at the anchor and does the next thing:
//!
//! | The anchor | The drive |
//! |---|---|
//! | a pending restore of the handoff | sends it, unless its target knows it already, and settles it by what the target says ([`settle`]) |
//! | archived | gives the sandbox to the next node ([`Handoff::turn`]), or gives the handoff up |
//! | anything else | is done |
//!
//! | A crash, or a lost answer, after | Leaves | Who goes on |
//! |---|---|---|
//! | the hold | a closure at the target | the source commits again: the hold answers at once |
//! | the commit | a target that was never asked | the source commits again and hears that it did; the admin worker's advance finds that the target knows nothing, and sends the restore |
//! | the target took the restore on, or runs the sandbox | a pending anchor | the next advance: the target says how it stands |
//! | a target was taken back | the archive, one tenancy up | the next advance gives it to the next node |
//! | the next node was named | a target that was never asked | as after the commit |
//!
//! A commit is refused, so that the source runs its guest again, only once the store said that it
//! did not apply. A target that is lost is passed over: its run, if it has one, has a tenancy the
//! anchor has left, and is ended when its node is back. A node that this replica may not call, or
//! cannot tell anything of, is waited for.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::planner::{Start, TARGETS};
use agentrun_cp_rules::handoff::{Handoff, Source, Turn};
use agentrun_cp_rules::settle::{Attempt, Contact, Evidence, SettleAction, settle};
use agentrun_error::PublicCode;
use agentrun_identity::{ExecutionId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    self as internal, ActiveAnchor, ArchiveCommitOutcome, ArchivedAnchor, HandoffRecovery,
    SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_singleflight::{FlightGroup, Leader};
use http::Method;
use tokio::time::Instant;

use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, Doubt, LostTarget};
use crate::nodes::{self, NodeEntry, NodeView};
use crate::owner::{Unresolved, unresolved};
use crate::registry::Incarnation;
use crate::restores::{self, Awaited, Pauses, Sent, Silence, Word, contact};
use crate::resume::ANSWER_WITHIN;
use crate::service::ApiService;
use crate::sources::{self, HeldFor, key_of, peer_holder};
use crate::store::encode;
use crate::targets::{self, Memory, Restore, Room};

/// How long the stop of a guest may have lasted when a target that refuses to hold its closure for
/// now, or cannot be reached, is asked once more.
const HOLD_RETRY_WINDOW: Duration = Duration::from_secs(5);

/// The wait before a target that did not hold a handoff's closure is asked again.
const HOLD_RETRY_EVERY: Duration = Duration::from_millis(250);

/// The longest an import may take where the cell states no stop timeout.
const STOP_TIMEOUT: Duration = Duration::from_secs(120);

/// How long one drive goes on: the admin worker starts the next one.
const DRIVE: Duration = Duration::from_secs(60);

/// How often a confirm that the store does not take is sent again: the guest runs by then.
const CONFIRM_AGAIN: Duration = Duration::from_secs(1);

/// How a drive ended.
#[derive(Clone, Debug)]
pub(crate) enum Driven {
    /// The handoff ended, or waits for something that this drive cannot hasten.
    Done,
    /// The store holds no handoff of the migration: it did not commit yet, or it ended.
    NotCommitted,
    Failed(Arc<ApiError>),
}

/// A commit that this replica just made. Nobody asked its target for anything yet.
struct Made {
    recovery: HandoffRecovery,
    /// The closure that the target was just told to hold.
    closure: Option<internal::AuthorizedArtifactDescriptor>,
    at: Instant,
}

/// What a target said when it was told to hold a handoff's closure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closure {
    Held,
    /// No node gave it, and the origin has it too: the restore reads it there.
    AtOrigin,
    Refused,
}

impl ApiService {
    /// The source's commit of a handoff. One that is refused was not applied: the source runs its
    /// guest again.
    pub async fn handoff_commit(
        self: &Arc<Self>,
        caller: internal::NodeInstanceKey,
        mut request: internal::HandoffCommitRequest,
    ) -> Result<internal::ArchiveCommitAnswer> {
        let migration = request.handoff.migration_id;
        let sandbox = SandboxId::parse(&request.commit.sandbox_id)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        let registry = self.owner().registry();
        let target = match registry.incarnation(&request.handoff.target).await {
            Incarnation::Callable(target) => target,
            Incarnation::Withdrawn | Incarnation::NotCallable => {
                return self.refuse_commit(migration).await;
            }
            // The registry was not read, which says nothing of the target: the source asks again.
            Incarnation::Unknown => {
                return Err(unresolved(Unresolved::OwnerUnavailable(Doubt::TableUnread)));
            }
        };
        let held = held_by(&request, sandbox, &self.nodes().view());
        let closure = self.hold_closure(&target, &held, sandbox, &request).await;
        match closure {
            Closure::Held => {
                tracing::info!(%migration, target = %target.node_id, "a handoff's target holds its closure");
                add_holder(&mut request.peers, &request.handoff.target);
            }
            Closure::AtOrigin => {}
            Closure::Refused => return self.refuse_commit(migration).await,
        }
        let at_origin = !request.commit.artifact.durable_locations.is_empty();
        let wrapped = internal::StoreHandoffCommit { caller, request };
        let (_, answer) = self
            .store()
            .call::<internal::StoreHandoffAnswer>(
                Method::POST,
                &InternalPath::new("/internal/v1/archives/handoffs"),
                Some(encode("handoff commit", &wrapped)?),
            )
            .await?;
        tracing::info!(%migration, outcome = ?answer.outcome, "a handoff's commit was answered");
        if answer.outcome == ArchiveCommitOutcome::Committed {
            let made = answer.recovery.map(|recovery| Made {
                recovery,
                closure: (!at_origin).then(|| of_peers(held)),
                at: Instant::now(),
            });
            let service = Arc::clone(self);
            tokio::spawn(agentrun_telemetry::with_request_id(
                agentrun_telemetry::request_id_or_new(),
                async move { service.hand_over(migration, sandbox, made).await },
            ));
        } else if closure == Closure::Held {
            self.release_closure(target, sandbox, held.artifact_id);
        }
        Ok(internal::ArchiveCommitAnswer {
            outcome: answer.outcome,
            stale: None,
        })
    }

    /// Refuses a commit. One that the store applied before, and whose answer was lost, is no
    /// longer the source's to take back: its guest may run elsewhere by now.
    async fn refuse_commit(&self, migration: Uuid) -> Result<internal::ArchiveCommitAnswer> {
        let operation = self.store().operation(migration).await?;
        let applied = operation.is_some_and(|operation| has_committed(&operation));
        Ok(internal::ArchiveCommitAnswer {
            outcome: match applied {
                true => ArchiveCommitOutcome::Committed,
                false => ArchiveCommitOutcome::Refused,
            },
            stale: None,
        })
    }

    /// Has `target` hold the closure of a stopped guest. An import that goes on is waited for as
    /// long as the source waits; a target that refuses is not.
    async fn hold_closure(
        &self,
        target: &NodeEntry,
        held: &internal::HeldArtifactDescriptor,
        sandbox: SandboxId,
        request: &internal::HandoffCommitRequest,
    ) -> Closure {
        let commit = &request.commit;
        let stop_timeout = self
            .migration_settings()
            .map_or(STOP_TIMEOUT, |s| Duration::from_secs(s.stop_timeout_secs));
        let left = commit.commit_not_after.saturating_sub(self.unix_ms());
        let patience = Duration::from_millis(u64::try_from(left).unwrap_or(0)).min(stop_timeout);
        let stopped = Duration::from_millis(request.source_ms.unwrap_or(0));
        let tenancy = next_tenancy(&commit.tenancy);
        let restore = HeldFor {
            operation: request.handoff.migration_id,
            sandbox,
            tenancy: &tenancy,
            until: commit.commit_not_after,
        };
        let began = Instant::now();
        let mut unreachable_since = None;
        loop {
            let left = patience.saturating_sub(began.elapsed());
            let asked = Instant::now();
            let error = match sources::hold(self.client(), target, held, restore, left).await {
                Ok(()) => return Closure::Held,
                Err(error) => error,
            };
            let retryable = matches!(
                error,
                ApiError::Answered {
                    retryable: true,
                    ..
                }
            );
            if retryable && !commit.artifact.durable_locations.is_empty() {
                tracing::info!(target = %target.node_id, %error, "the target holds nothing of a handoff's closure; it restores from the origin");
                return Closure::AtOrigin;
            }
            // An answer counts from the stop. Where there is none, an import may go on that took
            // long already: what counts is how long the target has been out of reach.
            let failing = if error.is_unreachable() {
                unreachable_since.get_or_insert(asked).elapsed()
            } else {
                unreachable_since = None;
                stopped + began.elapsed()
            };
            if hold_refused(&error, failing, HOLD_RETRY_WINDOW)
                || began.elapsed() + HOLD_RETRY_EVERY >= patience
            {
                tracing::info!(target = %target.node_id, %error, "the target does not hold a handoff's closure: the handoff is refused");
                return Closure::Refused;
            }
            tracing::debug!(target = %target.node_id, %error, "the target does not hold a handoff's closure yet; it is asked again");
            tokio::time::sleep(HOLD_RETRY_EVERY).await;
        }
    }

    /// Has `target` let go of the closure of a handoff that did not commit. It forgets one by its
    /// age too.
    fn release_closure(&self, target: Arc<NodeEntry>, sandbox: SandboxId, artifact_id: String) {
        let client = Arc::clone(self.client());
        tokio::spawn(async move {
            let body = internal::NodeArtifactReleaseRequest {
                tenant_id: sandbox.tenant().to_string(),
            };
            let path = InternalPath::new("/internal/v1/artifacts")
                .segment(&artifact_id)
                .verb("release");
            let released = match encode("closure release", &body) {
                Ok(body) => {
                    let patience = restores::NODE_CALL;
                    let call = client.send(&target, Method::POST, &path, Some(body), patience);
                    call.await.map(|_| ())
                }
                Err(error) => Err(error),
            };
            if let Err(error) = released {
                tracing::debug!(%sandbox, %error, "the closure of a refused handoff was not released");
            }
        });
    }

    /// Does what is next of a migration's handoff, until the sandbox runs or nothing can be done
    /// for now.
    pub async fn advance_migration(self: &Arc<Self>, id: Uuid) -> Result<internal::MigrationView> {
        let view = self.migration_operation(id).await?;
        let sandbox = view.sandbox_id.as_deref();
        let sandbox = sandbox.and_then(|sandbox| SandboxId::parse(sandbox).ok());
        let Some(sandbox) = sandbox.filter(|_| !crate::migration::terminal(view.status)) else {
            return Ok(crate::migration::view_of(&view));
        };
        let (driven, leader) = self.handoffs().attend(id);
        if let Some(leader) = leader {
            let service = Arc::clone(self);
            tokio::spawn(agentrun_telemetry::with_request_id(
                agentrun_telemetry::request_id_or_new(),
                async move { service.drive_handoff(leader, id, sandbox, None).await },
            ));
        }
        // The drive goes on without the call, which then says how far it is.
        let driven = tokio::time::timeout(ANSWER_WITHIN, driven).await;
        match driven.ok().flatten() {
            Some(Driven::Failed(error)) => Err(error.for_another()),
            Some(Driven::NotCommitted) => {
                self.start_if_lost(&view);
                self.migration(id).await
            }
            Some(Driven::Done) | None => self.migration(id).await,
        }
    }

    /// Drives a handoff whose commit the store just answered. A drive that somebody began before
    /// the commit may have found nothing to do.
    async fn hand_over(self: Arc<Self>, migration: Uuid, sandbox: SandboxId, made: Option<Made>) {
        loop {
            let (driven, leader) = self.handoffs().attend(migration);
            match leader {
                Some(leader) => {
                    return self.drive_handoff(leader, migration, sandbox, made).await;
                }
                None => match driven.await {
                    Some(Driven::NotCommitted) | None => {}
                    Some(Driven::Done | Driven::Failed(_)) => return,
                },
            }
        }
    }

    async fn drive_handoff(
        self: Arc<Self>,
        leader: Leader<Uuid, Driven>,
        migration: Uuid,
        sandbox: SandboxId,
        made: Option<Made>,
    ) {
        let driven = match Drive::of(&self, migration, sandbox, made).await {
            Ok(Some(drive)) => match drive.run().await {
                Ok(()) => Driven::Done,
                Err(error) => Driven::Failed(Arc::new(error)),
            },
            Ok(None) => Driven::NotCommitted,
            Err(error) => Driven::Failed(Arc::new(error)),
        };
        if let Driven::Failed(error) = &driven {
            tracing::info!(%migration, %sandbox, %error, "a handoff did not advance; the admin worker asks again");
        }
        leader.complete(driven);
    }

    /// The handoff of `sandbox` that is under way, if one is.
    pub(crate) async fn handoff_of(&self, sandbox: SandboxId) -> Result<Option<HandoffRecovery>> {
        let path = InternalPath::new("/internal/v1/handoffs").segment(sandbox);
        self.store().find(&path).await
    }

    fn unix_ms(&self) -> i64 {
        i64::try_from(self.clock().unix_ms()).unwrap_or(i64::MAX)
    }
}

/// The drivers of the handoffs of one replica.
pub(crate) type Drives = FlightGroup<Uuid, Driven>;

/// The drive of one handoff.
struct Drive {
    service: Arc<ApiService>,
    sandbox: SandboxId,
    recovery: HandoffRecovery,
    /// Where the checkpoint is read, once it is known.
    source: Option<internal::AuthorizedArtifactDescriptor>,
    /// The attempt whose target holds the closure and was asked nothing yet, as this drive knows.
    unasked: Option<Uuid>,
    /// What the placement step planned the last assignment by.
    planned: Option<Start>,
    /// The nodes that did not get the closure.
    without: Vec<Uuid>,
    /// When the commit was answered, where it was this replica's.
    committed: Option<Instant>,
    until: Instant,
}

/// What a pending restore came to.
enum Followed {
    /// The sandbox runs, or somebody else has the word.
    Ended,
    /// The target was taken back: the sandbox is archived again.
    Reverted,
}

/// What a target has to say of a restore that was just sent.
enum Told {
    Word(Box<Option<Word>>),
    /// It waits for what the restore needs: it is sent again.
    Waits,
}

impl Drive {
    /// None where the store holds no handoff of `migration`.
    async fn of(
        service: &Arc<ApiService>,
        migration: Uuid,
        sandbox: SandboxId,
        made: Option<Made>,
    ) -> Result<Option<Self>> {
        let (recovery, source, committed) = match made {
            Some(made) => (made.recovery, made.closure, Some(made.at)),
            None => match service.handoff_of(sandbox).await? {
                Some(recovery) if recovery.migration_id == migration => (recovery, None, None),
                _ => return Ok(None),
            },
        };
        let first = recovery.attempts.first();
        Ok(Some(Drive {
            service: Arc::clone(service),
            sandbox,
            unasked: first
                .filter(|_| committed.is_some())
                .map(|a| a.operation_id),
            recovery,
            source,
            planned: None,
            without: Vec::new(),
            committed,
            until: Instant::now() + DRIVE,
        }))
    }

    async fn run(mut self) -> Result<()> {
        let mut assigned = 0;
        loop {
            match self.recovery.anchor.clone() {
                SandboxAnchor::ActiveAnchor(active) => match self.follow(&active).await? {
                    Followed::Ended => return Ok(()),
                    Followed::Reverted if Instant::now() >= self.until => return Ok(()),
                    Followed::Reverted => {}
                },
                SandboxAnchor::ArchivedAnchor(archive) => {
                    if assigned == TARGETS || !self.assign(&archive).await? {
                        return Ok(());
                    }
                    assigned += 1;
                }
                SandboxAnchor::DeletedAnchor(_) => return Ok(()),
            }
        }
    }

    fn migration(&self) -> OperationId {
        OperationId::from_uuid(self.recovery.migration_id)
    }

    fn is_running(&self) -> bool {
        self.recovery.mode == internal::HandoffExpiryMode::Running
    }

    /// Gives the archived sandbox to the next node. False where nobody gets it now: the handoff is
    /// given up, or somebody else has the word.
    async fn assign(&mut self, archive: &ArchivedAnchor) -> Result<bool> {
        loop {
            let (source, itself) = self.source_node().await;
            let turn = Handoff {
                source: &self.recovery.source,
                attempts: &self.recovery.attempts,
                retry_attempts: u64::try_from(self.recovery.retry_attempts).unwrap_or(0),
                retry_until_ms: self.recovery.retry_until_ms,
            }
            .turn(source, self.service.unix_ms());
            let start = self.start_of(archive)?;
            let (another, or_source, source_closed) = match turn {
                Turn::GiveUp => {
                    self.give_up().await?;
                    return Ok(false);
                }
                Turn::Wait => return Ok(false),
                Turn::Source => (None, true, false),
                Turn::Another {
                    or_source,
                    source_closed,
                } => (self.candidate(start.as_ref()), or_source, source_closed),
            };
            let is_another = another.is_some();
            let Some(node) = another.or(itself.filter(|_| or_source)) else {
                let virt = self.service.creator().tenant_virt(self.sandbox.tenant())?;
                let placer = self.service.creator().placer();
                return Err(targets::no_target(&placer.node_facts(), virt));
            };
            let n = self.recovery.attempts.len() as u64;
            let assign = internal::HandoffAssignRequest {
                expect_tenancy: archive.tenancy.clone(),
                target: key_of(&node),
                operation_id: restore_attempt(self.migration(), n).uuid(),
                lease_until: self.service.unix_ms().saturating_add(self.lease_ms()),
                source_closed: source_closed.then_some(true),
            };
            // The node gets the closure before the store names it: what cannot be brought leaves
            // nothing to take back.
            let tenancy = next_tenancy(&archive.tenancy);
            if let Err(error) = self.bring(&node, &tenancy, assign.lease_until).await
                && is_another
            {
                tracing::info!(sandbox = %self.sandbox, node = %node.node_id, %error, "a handoff's next target did not get the closure");
                self.without.push(node.instance);
                if self.without.len() > TARGETS {
                    return Err(error);
                }
                continue;
            }
            let path = InternalPath::new("/internal/v1/handoffs")
                .segment(self.sandbox)
                .verb("assign");
            let body = encode("handoff assignment", &assign)?;
            let written: Result<internal::AnchorWrite> =
                self.service.store_write(Method::POST, &path, body).await;
            let written = match written {
                Ok(written) => written,
                Err(error) if error.is_final() => {
                    tracing::info!(sandbox = %self.sandbox, node = %node.node_id, %error, "a handoff was not assigned: somebody else has the word");
                    return Ok(false);
                }
                Err(error) => return Err(error),
            };
            self.recovery.attempts.push(internal::HandoffAttempt {
                owner: assign.target,
                tenancy,
                operation_id: assign.operation_id,
                lease_until: assign.lease_until,
            });
            self.recovery.anchor = written.anchor;
            self.unasked = Some(assign.operation_id);
            self.planned = start.filter(|_| is_another);
            return Ok(true);
        }
    }

    /// The checkpoint stays an archive, which any resume of the sandbox starts from.
    async fn give_up(&self) -> Result<()> {
        let path = InternalPath::new("/internal/v1/handoffs")
            .segment(self.sandbox)
            .verb("exhaust");
        let answer = self
            .service
            .store()
            .call::<internal::AnchorWrite>(Method::POST, &path, None)
            .await;
        match answer {
            Ok(_) => Ok(()),
            // By the store's clock there is time left, or somebody else has the word.
            Err(error) if error.is_final() => {
                tracing::debug!(sandbox = %self.sandbox, %error, "a handoff was not given up");
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn lease_ms(&self) -> i64 {
        let secs = self
            .service
            .migration_settings()
            .map_or(120, |s| s.restore_lease_secs);
        i64::try_from(secs.saturating_mul(1_000)).unwrap_or(i64::MAX)
    }

    /// The node that gave the sandbox away, and what is known of it. One that started again has its
    /// files still, under another incarnation.
    async fn source_node(&self) -> (Source, Option<Arc<NodeEntry>>) {
        let key = &self.recovery.source;
        let registry = self.service.owner().registry();
        let found = match registry.incarnation(key).await {
            Incarnation::Withdrawn => {
                let newest = registry.newest(&key.node_id);
                newest.unwrap_or(Incarnation::Withdrawn)
            }
            found => found,
        };
        match found {
            Incarnation::Callable(node) => {
                let placer = self.service.creator().placer();
                let leaves = placer.operator_drain(&targets::key_of(&node)) == Some(true);
                match contact(&self.service, &node) {
                    Contact::Stale => (Source::Gone, None),
                    _ if leaves => (Source::Leaving, Some(node)),
                    _ => (Source::Open, Some(node)),
                }
            }
            Incarnation::Withdrawn => (Source::Gone, None),
            Incarnation::NotCallable | Incarnation::Unknown => (Source::Unsure, None),
        }
    }

    /// What the placement step plans the next attempt by; none where no node can take it. Where
    /// this replica cannot tell the tenant's kind of node the attempt waits.
    fn start_of(&self, archive: &ArchivedAnchor) -> Result<Option<Start>> {
        let recovery = &self.recovery;
        let spec = &archive.restore_spec;
        let virt = self.service.creator().tenant_virt(self.sandbox.tenant())?;
        let view = self.service.nodes().view();
        let source = view.incarnation(&recovery.source.node_id, &recovery.source.instance_uid);
        let start = Restore {
            operation: restore_attempt(self.migration(), recovery.attempts.len() as u64),
            room: Room::of(&spec.resources),
            virt,
            template_ref: &spec.template_ref,
            mounts: spec.mounts.as_deref().unwrap_or_default(),
            network: &spec.effective_network.required_capabilities,
            rootfs: &recovery.restore_plan.rootfs,
            remote_memory: &recovery.restore_plan.remote_memory,
            memory: Some(Memory {
                image: agentrun_identity::ArtifactId::parse(&recovery.artifact_id).ok(),
                ..Memory::of_guest(&spec.cpu_template, source.map(Arc::as_ref))
            }),
        }
        .start();
        Ok(start.ok())
    }

    /// The best node that had no attempt, beside the source. The closure comes from other nodes,
    /// so it needs a way to them.
    fn candidate(&self, start: Option<&Start>) -> Option<Arc<NodeEntry>> {
        let recovery = &self.recovery;
        let placer = self.service.creator().placer().as_ref();
        let targets = targets::targets(placer, &self.service.nodes().view(), start?, |node| {
            let mut tried = recovery.attempts.iter().map(|a| a.owner.instance_uid);
            node.peer.is_some()
                && node.node_id.as_str() != recovery.source.node_id
                && !self.without.contains(&node.instance)
                && !tried.any(|instance| instance == node.instance)
        });
        targets.into_iter().next()
    }

    /// Where the next restore reads the checkpoint.
    async fn checkpoint(&mut self) -> Result<internal::AuthorizedArtifactDescriptor> {
        if let Some(source) = &self.source {
            return Ok(source.clone());
        }
        let recovery = &self.recovery;
        let service = &self.service;
        let record = service
            .checkpoint(&recovery.artifact_id, self.sandbox)
            .await?;
        let view = service.nodes().view();
        let source = sources::source_of(&record, Some(&recovery.peers), &view);
        let mut source = source.ok_or_else(|| {
            ApiError::refused(
                PublicCode::ArtifactUnavailable,
                "no node and no origin is known to hold the checkpoint",
            )
        })?;
        if let Some(held) = &mut source.held {
            held.holders = sources::there(service, std::mem::take(&mut held.holders)).await?;
        }
        Ok(self.source.insert(source).clone())
    }

    /// Has `node` hold the checkpoint, where other nodes alone have it.
    async fn bring(&mut self, node: &NodeEntry, tenancy: &str, until: i64) -> Result<()> {
        let source = sources::told(&self.checkpoint().await?, node);
        let Some(held) = &source.held else {
            return Ok(());
        };
        let restore = HeldFor {
            operation: self.recovery.migration_id,
            sandbox: self.sandbox,
            tenancy,
            until,
        };
        sources::hold(self.service.client(), node, held, restore, nodes::VM_WORK).await
    }

    /// Follows the pending restore of `active` to its end.
    async fn follow(&mut self, active: &ActiveAnchor) -> Result<Followed> {
        let service = Arc::clone(&self.service);
        let Some(restore) = Awaited::of(&service, self.sandbox, active) else {
            return Ok(Followed::Ended);
        };
        let pending = restore.pending;
        let mut attempts = self.recovery.attempts.iter();
        let Some(n) = attempts.position(|a| a.operation_id == pending.operation_id) else {
            return Ok(Followed::Ended);
        };
        let fence_after = service.archive_settings().fence_after;
        let fence_after = i64::try_from(fence_after.as_millis()).unwrap_or(i64::MAX);
        let is_first = self.unasked.take() == Some(pending.operation_id);
        let (mut to_send, mut sent) = (is_first, is_first);
        let mut silence = Silence::default();
        let mut pauses = Pauses::new();
        let mut known: Option<Word> = None;
        loop {
            if std::mem::take(&mut to_send)
                && let Incarnation::Callable(target) = restore.incarnation().await
            {
                match self.send(&restore, &target, n, is_first).await? {
                    Told::Word(word) => known = *word,
                    Told::Waits => {
                        sent = false;
                        pauses.wait().await;
                    }
                }
            }
            let word = match known.take() {
                Some(word) => word,
                // Of a node that it may not call this replica learns nothing however long it asks.
                None if matches!(restore.incarnation().await, Incarnation::NotCallable) => {
                    return Ok(Followed::Ended);
                }
                None => restore.ask(&mut silence).await?,
            };
            let evidence = word.evidence;
            let now = service.unix_ms();
            let lease_over = now >= pending.lease_until;
            let unknown = evidence == Evidence::Status(internal::NodeRestoreState::Unknown);
            if unknown && !sent && !lease_over {
                (to_send, sent) = (true, true);
                continue;
            }
            let attempt = Attempt {
                age_ms: now.saturating_sub(pending.assigned_at),
                lease_over,
                of_migration: false,
                answered: evidence == Evidence::Silent && restore.was_handed_out().await,
            };
            match settle(evidence, attempt, fence_after) {
                SettleAction::Confirm => {
                    self.confirm(active, word).await?;
                    tracing::info!(
                        migration = %self.recovery.migration_id, sandbox = %self.sandbox,
                        node = %active.owner.node_id, "a handoff settled on its target"
                    );
                    return Ok(Followed::Ended);
                }
                SettleAction::Revert => return self.revert(active, n).await,
                SettleAction::PassOver => {
                    let lost = LostTarget::of(evidence);
                    let metric = &API_METRICS.restore_targets_passed_over_total;
                    metric.with(lost).inc();
                    tracing::warn!(
                        sandbox = %self.sandbox, node = %active.owner.node_id, tenancy = %active.tenancy,
                        why = ?lost, "a handoff's target is lost: the next one restores the sandbox"
                    );
                    let followed = self.revert(active, n).await?;
                    restore.discard();
                    return Ok(followed);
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
                // It did work that only its node knows of.
                SettleAction::Wait if evidence == Evidence::Silent => return Ok(Followed::Ended),
                SettleAction::Wait => {}
            }
            if Instant::now() >= self.until {
                return Ok(Followed::Ended);
            }
            pauses.wait().await;
        }
    }

    /// Sends `target` the `n`th restore of the handoff.
    async fn send(
        &mut self,
        restore: &Awaited<'_>,
        target: &Arc<NodeEntry>,
        n: usize,
        holds_closure: bool,
    ) -> Result<Told> {
        let active = restore.active;
        if !holds_closure {
            let until = restore.pending.lease_until;
            if let Err(error) = self.bring(target, &active.tenancy, until).await {
                tracing::info!(sandbox = %self.sandbox, node = %target.node_id, %error, "a handoff's target did not get the closure");
                return Ok(Told::Word(Box::new(restore.fence().await.ok())));
            }
        }
        let source = sources::told(&self.checkpoint().await?, target);
        let plan = &self.recovery.restore_plan;
        let request = internal::NodeRestoreRequest {
            restart_application: None,
            request_id: crate::service::request_uuid(),
            operation_id: restore.pending.operation_id,
            operation_digest: plan.operation_digest.clone(),
            tenant_id: self.sandbox.tenant().to_string(),
            tenancy: active.tenancy.clone(),
            instance_uid: target.instance,
            execution_id: ExecutionId::resume_execution(OperationId::from_uuid(
                restore.pending.operation_id,
            ))
            .uuid(),
            resume_mode: restore.pending.resume_mode,
            source,
            restore_spec: active.restore_spec.clone(),
            virt: (self.service.creator())
                .tenant_policy(self.sandbox.tenant())?
                .virt,
            remote_memory: plan.remote_memory.clone(),
            rootfs: plan.rootfs.clone(),
            lease_expires_at: restore.pending.lease_until,
            expires_at: self.recovery.expires_at_ms.unwrap_or(0),
            archive_after_secs: plan.archive_after_secs,
            network_authority: plan.network_authority.clone(),
            archive_target: plan.archive_target,
            replica_period_secs: plan.replica_period_secs,
            diagnostics: plan.diagnostics.clone(),
            expiry: Some(internal::RestoreExpiry::Inherited),
            activation: Some(match self.is_running() {
                true => internal::RestoreActivation::Run,
                false => internal::RestoreActivation::Pause,
            }),
            // The first target holds room since before the guest stopped.
            inbound_hold: (n == 0).then_some(self.recovery.migration_id),
        };
        let body = encode("restore", &request)?;
        let start = self.planned.take();
        let placer = Arc::clone(self.service.creator().placer());
        let node = targets::key_of(target);
        if let Some(start) = &start {
            placer.start_sent(start, &node);
        }
        let sent = restore.send(target, body, nodes::VM_WORK).await;
        if let Some(start) = &start {
            placer.start_answered(start, &node, sent.said());
        }
        Ok(match sent {
            Sent::Answered(answered) => match *answered {
                Ok(answer) => Told::Word(Box::new(Some(Word {
                    evidence: Evidence::Status(internal::NodeRestoreState::Running),
                    ready: Some((Arc::clone(target), answer.body)),
                }))),
                Err(error) if source_waits(&self.recovery, active, &error) => {
                    tracing::info!(sandbox = %self.sandbox, %error, "a handoff's source waits for what its restore needs; it is asked again");
                    Told::Waits
                }
                Err(error) => {
                    tracing::info!(sandbox = %self.sandbox, node = %target.node_id, %error, "a handoff's target did not restore the sandbox");
                    Told::Word(Box::new(restore.after(&error).await))
                }
            },
            Sent::Overtaken(word) => Told::Word(Box::new(Some(*word))),
        })
    }

    /// The sandbox runs, or lies paused, where `active` names it: this replica's hints say so, and
    /// the anchor does.
    async fn confirm(&self, active: &ActiveAnchor, word: Word) -> Result<()> {
        let Some(pending) = &active.pending else {
            return Ok(());
        };
        let now = self.service.unix_ms();
        if self.is_running()
            && let Some((node, ready)) = &word.ready
        {
            let owner = self.service.owner();
            owner.publish_anchored(node, &ready.sandbox, &active.tenancy);
        }
        let run = ExecutionId::resume_execution(OperationId::from_uuid(pending.operation_id));
        let after_commit = self.committed.map(|at| at.elapsed().as_millis());
        let confirm = internal::HandoffConfirmRequest {
            owner: active.owner.clone(),
            tenancy: active.tenancy.clone(),
            operation_id: pending.operation_id,
            mode: match self.is_running() {
                true => internal::HandoffAdoptedMode::Running,
                false => internal::HandoffAdoptedMode::Paused,
            },
            execution_id: Some(run.uuid()),
            activated_at_ms: now,
            after_commit_ms: after_commit.and_then(|ms| ms.try_into().ok()),
        };
        let body = encode("handoff confirm", &confirm)?;
        let path = InternalPath::new("/internal/v1/handoffs")
            .segment(self.sandbox)
            .verb("confirm");
        let sandbox = self.sandbox;
        let settled = move |error: &ApiError| {
            // Another drive confirmed it, or a kill was faster.
            if error.is_final() {
                tracing::debug!(%sandbox, %error, "a handoff's run was not confirmed");
            }
            error.is_final()
        };
        let service = Arc::clone(&self.service);
        let write = service.store_write::<internal::AnchorWrite>(Method::POST, &path, body.clone());
        match write.await {
            Err(error) if !settled(&error) => {}
            _ => return Ok(()),
        }
        // The guest runs: nobody waits for this any more.
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CONFIRM_AGAIN).await;
                let write =
                    service.store_write::<internal::AnchorWrite>(Method::POST, &path, body.clone());
                match write.await {
                    Err(error) if !settled(&error) => {}
                    _ => return,
                }
            }
        });
        Ok(())
    }

    /// Takes the assignment of `active` back, the `n`th of the handoff.
    async fn revert(&mut self, active: &ActiveAnchor, n: usize) -> Result<Followed> {
        let Some(pending) = &active.pending else {
            return Ok(Followed::Ended);
        };
        let command = internal::AnchorCommand::RevertAnchorCommand(internal::RevertAnchorCommand {
            command: internal::revert_anchor_command::Command::Revert,
            owner: active.owner.clone(),
            tenancy: active.tenancy.clone(),
            operation_id: pending.operation_id,
        });
        match self.service.anchor_write(self.sandbox, &command).await {
            Ok(written) => self.recovery.anchor = written.anchor,
            Err(error) if error.is_final() => {
                tracing::debug!(sandbox = %self.sandbox, %error, "a handoff's attempt was not taken back: somebody else has the word");
                return Ok(Followed::Ended);
            }
            Err(error) => return Err(error),
        }
        if n == 0 {
            // Where its restore did not take the room, it is held for nobody now.
            let view = self.service.nodes().view();
            let target = view.incarnation(&active.owner.node_id, &active.owner.instance_uid);
            if let Some(target) = target.cloned() {
                let (sandbox, migration) = (self.sandbox, self.migration());
                let service = Arc::clone(&self.service);
                tokio::spawn(async move {
                    service.release_inbound(&target, sandbox, migration).await;
                });
            }
        }
        Ok(Followed::Reverted)
    }
}

/// Whether the store applied the handoff of `migration`, whatever became of it since.
pub(crate) fn has_committed(migration: &internal::InternalOperationView) -> bool {
    migration.sandbox_progress == Some(internal::SandboxProgress::ArchiveCommitted)
        || migration.status == internal::OperationStatus::Completed
}

/// The closure that `request` commits, as its target imports it: the source holds it.
fn held_by(
    request: &internal::HandoffCommitRequest,
    sandbox: SandboxId,
    view: &NodeView,
) -> internal::HeldArtifactDescriptor {
    let artifact = &request.commit.artifact;
    let holders = request.peers.holders.iter();
    internal::HeldArtifactDescriptor {
        artifact_id: artifact.artifact_id.clone(),
        kind: internal::ArtifactKind::Snapshot,
        manifest_digest: artifact.manifest_digest.clone(),
        tenant_id: sandbox.tenant().to_string(),
        compatibility_fingerprint: artifact.compatibility_fingerprint.clone(),
        cpu_template: artifact.cpu_template.clone(),
        restore_format: artifact.restore_format.clone(),
        agent_wire: artifact.agent_wire.clone(),
        memory_base: artifact.memory_base.clone(),
        boot_fingerprint: artifact.boot_fingerprint.clone(),
        vcpus: artifact.vcpus,
        mem_mib: artifact.mem_mib,
        disk_mib: artifact.disk_mib,
        root: request.peers.root.clone(),
        holders: holders.map(|holder| peer_holder(view, holder)).collect(),
        memory_chain: artifact.memory_chain.clone(),
        rootfs_chain: artifact.rootfs_chain.clone(),
    }
}

/// A restore's source that no origin has.
fn of_peers(held: internal::HeldArtifactDescriptor) -> internal::AuthorizedArtifactDescriptor {
    internal::AuthorizedArtifactDescriptor {
        kind: internal::AuthorizedArtifactKind::Held,
        sealed: None,
        committed: None,
        ready: None,
        held: Some(held),
    }
}

/// Whether `error` of a target that was told to hold a handoff's closure, and that has been
/// failing for `failing`, ends the handoff as refused: a refusal no retry mends does at once; an
/// answer a retry may mend, or none, does once `window` is spent.
fn hold_refused(error: &ApiError, failing: Duration, window: Duration) -> bool {
    let for_good = matches!(
        error,
        ApiError::Answered {
            retryable: false,
            ..
        }
    );
    for_good || failing >= window
}

/// Whether the refusal `error` of the restore of `active` leaves it to be sent again: the source's
/// own, the last, waits for the image its build makes of the chain its rounds sealed.
fn source_waits(recovery: &HandoffRecovery, active: &ActiveAnchor, error: &ApiError) -> bool {
    active.owner.node_id == recovery.source.node_id
        && matches!(
            error,
            ApiError::Answered {
                code: internal::InternalErrorCode::ArtifactUnavailable,
                retryable: true,
                ..
            }
        )
}

/// The restore operation of a handoff's `n`-th attempt.
pub(crate) fn restore_attempt(migration: OperationId, n: u64) -> OperationId {
    OperationId::resume_attempt(migration, n.saturating_add(1))
}

fn next_tenancy(tenancy: &str) -> String {
    tenancy
        .parse::<u64>()
        .map_or_else(|_| tenancy.to_owned(), |t| t.saturating_add(1).to_string())
}

/// The most holders a closure's peers name.
const MOST_HOLDERS: usize = 16;

/// Names `holder` among the `peers` that hold a closure, once: a handoff's target holds it from
/// before the commit, so a later candidate imports it though the source is gone.
fn add_holder(peers: &mut internal::PeerHeld, holder: &internal::NodeInstanceKey) {
    if !peers.holders.contains(holder) && peers.holders.len() < MOST_HOLDERS {
        peers.holders.push(holder.clone());
    }
}

#[cfg(test)]
#[path = "handoff.test.rs"]
mod tests;
