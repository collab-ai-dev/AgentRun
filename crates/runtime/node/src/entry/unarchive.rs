//! An archived resume on its target node, as far as the node takes part: the restore of an
//! archived sandbox at the tenancy the anchor's resume gave this node, under the restore's lease;
//! the fence that refuses a restore at a tenancy or below; and the status a resume settles from.
//!
//! The node takes a restore on before it resolves the checkpoint: one transaction reads the
//! refusals and the lease and records the attempt, so from then on, through the fetch and the
//! start, the node says that the restore is under way. The restore itself is a create by restore
//! whose admitting transaction reads the refusals and the lease once more, clears the terminal
//! row an archive's commit left, writes the `restoring` row at the given tenancy and drops the
//! attempt's record. An attempt that ends without a run records how it failed; one that waits
//! for an image this node still builds leaves no record, and is asked again at its tenancy. The
//! checkpoint is the kept copy of the archive where this node holds it, else the publication
//! fetched from the origin.
//!
//! Status and fence answer from the same records, over one transaction of the sandbox's shard,
//! so a caller that acts on `fenced` or `failed` never leaves a run behind: a fence writes its
//! refusal (of every restore of the sandbox at its tenancy or below, until the latest lease the
//! node admits) only where no run and no attempt of that tenancy stands. A discard ends a run
//! whose anchor moved on, where the node still holds exactly that run: it refuses the run's
//! tenancy as a fence does, then kills it under an internal kill of that run.

use std::time::{Duration, Instant};

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{ExecutionId, InternalKill, OperationId, SandboxId, Tenancy};
use agentrun_launch::{ArchivedRestore, Refusal, RefusalCode, StartAttempt, check_start};
use agentrun_node_store::{
    NodeState, RestoreAttempt, RestoreRefusal, SandboxEntry, ShardTxn, WriterUse,
};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, AttemptGuard, Cancels, Engine, Entered, ErrorRecord, Starts};
use crate::entry::kill::KillCause;
use crate::entry::remote::RemoteDisk;
use crate::entry::{
    ArchivedLease, CreateOutcome, CreateRequest, RemoteCheckpoint, StartOptions, StartSource,
};
use crate::error::{EngineError, Result, StaleInstanceSnafu, StoreSnafu};

/// The longest restore lease the node admits, with the clock allowance it grants the control
/// plane: a refusal is kept as long.
pub const LONGEST_LEASE: Duration = Duration::from_secs(3_600 + 30);

/// How long past its lease the record of a restore attempt stands.
const ATTEMPT_KEEP: Duration = Duration::from_secs(3_600);

/// The published checkpoint a restore fetches, with its chained disks.
pub type PublishedClosure = (RemoteCheckpoint, Vec<RemoteDisk>);

/// What a node answers of an archived restore it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RestoreStatus {
    /// The run is restored at the tenancy and holds the sandbox, running, paused or between.
    Running,
    /// The restore is under way, or a VM of it may live.
    Restoring,
    /// The restore failed: no run of it holds the sandbox, and none starts.
    Failed,
    /// The node knows no restore of the sandbox at the tenancy.
    Unknown,
}

/// What a discard of a superseded run answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscardOutcome {
    /// The run was ended, and its tenancy is refused.
    Discarded,
    /// The node holds no live run of the sandbox.
    AlreadyEnded,
    /// The node's run is not the one named, or a handoff of it decides its end.
    Stale,
}

/// What a fence of an archived restore answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FenceOutcome {
    /// Every restore at the tenancy or below is refused until the latest lease the node admits.
    Fenced,
    /// The restore ran already: its run holds the sandbox.
    Restored,
    /// The restore is under way, or a VM of it may live: nothing was refused.
    Restoring,
    /// The restore failed already, and is refused as a fenced one is.
    Failed,
}

/// What the transaction that takes a restore on decided.
enum Accept {
    /// The restore is on: its attempt is recorded.
    Go,
    /// A run of this tenancy stands: the row answers.
    Holds,
    /// The restore is refused; `record` where the refusal is the attempt's end.
    Refused {
        error: Box<EngineError>,
        record: bool,
    },
}

/// Whether an ended row says that the run at its tenancy is over for good. The row of a start
/// that never ran here does not: such a start may be asked again.
fn run_is_over(row: &SandboxEntry) -> bool {
    row.record.ended_here != Some(false)
        || matches!(
            row.record.end_reason.as_deref(),
            Some("archived" | crate::entry::kill::SUPERSEDED)
        )
}

/// Whether `row` is of the run `execution` at `tenancy`.
fn is_run(row: &SandboxEntry, tenancy: Tenancy, execution: ExecutionId) -> bool {
    row.record.tenancy == tenancy && row.record.execution_id == Some(execution)
}

/// What the records of a sandbox's shard say of its restore at `tenancy`: the row of that
/// tenancy first, then the attempt, then a refusal still kept.
fn judge(
    row: Option<&SandboxEntry>,
    attempt: Option<&RestoreAttempt>,
    refused: bool,
    tenancy: Tenancy,
) -> RestoreStatus {
    if let Some(row) = row.filter(|row| row.record.tenancy == tenancy) {
        if row.state.shows_finished_restore() {
            return RestoreStatus::Running;
        }
        if row.state != NodeState::Ended {
            return RestoreStatus::Restoring;
        }
        if run_is_over(row) {
            return RestoreStatus::Failed;
        }
    }
    match attempt.filter(|attempt| attempt.tenancy == tenancy) {
        Some(attempt) if attempt.failure.is_none() => RestoreStatus::Restoring,
        Some(_) => RestoreStatus::Failed,
        None if refused => RestoreStatus::Failed,
        None => RestoreStatus::Unknown,
    }
}

/// Whether `refusal` refuses a restore at `tenancy` now.
fn refuses(refusal: Option<&RestoreRefusal>, tenancy: Tenancy, now_ms: i64) -> bool {
    refusal.is_some_and(|refusal| refusal.tenancy >= tenancy && refusal.keep_until_ms >= now_ms)
}

fn stale(detail: &'static str) -> EngineError {
    EngineError::refused(Refusal::new(RefusalCode::StaleGeneration, detail))
}

/// Refuses every restore of `sandbox` at `tenancy` or below until `keep_until_ms`.
fn put_refusal(
    txn: &mut ShardTxn<'_>,
    sandbox: SandboxId,
    tenancy: Tenancy,
    keep_until_ms: i64,
) -> agentrun_node_store::Result<()> {
    let held = txn.view().restore_refusal(&sandbox)?;
    let (tenancy, keep_until_ms) = held.map_or((tenancy, keep_until_ms), |held| {
        (
            held.tenancy.max(tenancy),
            held.keep_until_ms.max(keep_until_ms),
        )
    });
    txn.put_restore_refusal(&RestoreRefusal {
        sandbox_id: sandbox,
        tenancy,
        keep_until_ms,
    })
}

/// The record of the attempt `request` makes under `lease`, under way.
fn attempt_of(request: &CreateRequest, lease: ArchivedLease) -> RestoreAttempt {
    let keep = i64::try_from(ATTEMPT_KEEP.as_millis()).unwrap_or(i64::MAX);
    RestoreAttempt {
        sandbox_id: request.sandbox_id,
        tenancy: lease.tenancy,
        digest: request.digest,
        keep_until_ms: lease.lease_until_ms.saturating_add(keep),
        failure: None,
    }
}

/// Whether the node takes on the restore `request` makes under `lease`, from what its shard
/// holds of the sandbox. The caller owns the registry's attempt, so no other delivery of the
/// restore runs.
fn accept(
    row: Option<&SandboxEntry>,
    attempt: Option<&RestoreAttempt>,
    refused: bool,
    request: &CreateRequest,
    lease: ArchivedLease,
    now_ms: i64,
) -> Accept {
    let tenancy = lease.tenancy;
    let ended = |error| Accept::Refused {
        error: Box::new(error),
        record: true,
    };
    let not_mine = |error| Accept::Refused {
        error: Box::new(error),
        record: false,
    };
    let newest = row
        .map(|row| row.record.tenancy)
        .max(attempt.map(|attempt| attempt.tenancy));
    if newest.is_some_and(|newest| newest > tenancy) {
        return not_mine(stale(
            "the sandbox was given to this node at a higher tenancy",
        ));
    }
    if let Some(row) = row.filter(|row| row.state != NodeState::Ended) {
        if row.record.tenancy == tenancy {
            return Accept::Holds;
        }
        // A run its anchor moved away from still stands here: its owner is told, and ends it.
        return ended(EngineError::conflict(
            row.sandbox_id,
            row.state,
            "restore over its superseded run",
        ));
    }
    let operation = || {
        request
            .placement_operation_id
            .unwrap_or_else(OperationId::new_create)
    };
    if let Some(attempt) = attempt.filter(|attempt| attempt.tenancy == tenancy) {
        if attempt.digest != request.digest {
            return not_mine(EngineError::IdempotencyConflict {
                operation: operation(),
                location: snafu::location!(),
            });
        }
        if let Some(failure) = &attempt.failure {
            return not_mine(ErrorRecord::of_text(failure).to_error(operation()));
        }
    }
    if row.is_some_and(|row| row.record.tenancy == tenancy && run_is_over(row)) {
        return not_mine(stale("the run of this tenancy ended here"));
    }
    let gate = StartAttempt {
        cancelled: false,
        not_after_unix_ms: None,
        fork_child_cancelled: false,
        archived_restore: Some(ArchivedRestore {
            fenced_or_discarded: refused,
            lease_expires_unix_ms: u64::try_from(lease.lease_until_ms).unwrap_or(0),
        }),
    };
    match check_start(&gate, u64::try_from(now_ms).unwrap_or(0)) {
        Ok(()) => Accept::Go,
        Err(refusal) => ended(EngineError::refused(refusal)),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Restores an archived sandbox on this node, the target of its archived resume: at the
    /// tenancy and under the lease of `lease`, from the kept copy of the archive where this node
    /// holds it, else from the publication `remote` names.
    pub fn restore_archived(
        &self,
        request: CreateRequest,
        lease: ArchivedLease,
        remote: Option<PublishedClosure>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.restore_archived_from(request, lease, options, |_| Ok(remote))
    }

    /// [`Engine::restore_archived`] whose publication `resolve` names, within the time it is
    /// given, once the node has taken the restore on: a status or a fence that arrives while the
    /// checkpoint is resolved and fetched finds the restore under way.
    pub fn restore_archived_from<E>(
        &self,
        mut request: CreateRequest,
        lease: ArchivedLease,
        options: StartOptions,
        resolve: impl FnOnce(Duration) -> std::result::Result<Option<PublishedClosure>, E>,
    ) -> std::result::Result<CreateOutcome, E>
    where
        E: From<EngineError> + ErrorExt,
    {
        let core = &self.core;
        core.check_alive()?;
        if request
            .target_instance
            .is_some_and(|target| target != core.identity.instance())
        {
            return Err(StaleInstanceSnafu.build().into());
        }
        let now = core.now_ms();
        let longest = i64::try_from(LONGEST_LEASE.as_millis()).unwrap_or(i64::MAX);
        if lease.lease_until_ms > now.saturating_add(longest) {
            return Err(EngineError::invalid(
                "a restore lease that ends past the longest lease the node admits",
            )
            .into());
        }
        if lease.tenancy == Tenancy::BIRTH {
            return Err(EngineError::invalid(
                "an archived resume restores above the birth tenancy",
            )
            .into());
        }
        let StartSource::Checkpoint { artifact_id } = &request.source else {
            return Err(EngineError::invalid("an archived restore names its checkpoint").into());
        };
        let artifact_id = *artifact_id;
        // A restart settles the attempts it finds before the node takes new ones on.
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory").into());
        }
        // The restore's own deadline: the lesser of the longest create budget and the lease.
        let left = Duration::from_millis(u64::try_from(lease.lease_until_ms - now).unwrap_or(0));
        request.budget = request
            .budget
            .min(core.settings.max_create_budget)
            .min(left);
        let deadline = Instant::now() + request.budget;
        let sandbox = request.sandbox_id;
        let starts = Starts::Another(lease.execution);
        // A second delivery waits the first out, then finds its answer in the store.
        let attempt = loop {
            match core.attempts.enter(sandbox, starts, deadline) {
                Entered::Mine(attempt) => break attempt,
                Entered::Joined(join) => {
                    if !join.wait(deadline) {
                        return Err(EngineError::recovering(format!(
                            "the attempt of {sandbox} still runs"
                        ))
                        .into());
                    }
                }
            }
        };
        let options = StartOptions {
            archived: Some(lease),
            ..options
        };
        let created = if self.accept_restore(&request, lease)? {
            match self.restore_accepted(&mut request, artifact_id, &options, &attempt, resolve) {
                Ok(created) => created,
                Err(error) => {
                    // A cancel is the attempt's end, whatever its fetch died of.
                    let error = match attempt.check() {
                        Err(ended @ EngineError::Cancelled { .. }) => E::from(ended),
                        _ => error,
                    };
                    self.record_failed_restore(&request, lease, &error);
                    return Err(error);
                }
            }
        } else {
            let _lock = core.lock(sandbox, Access::Mutate)?;
            self.dedup(&request, &options)?
                .ok_or_else(|| EngineError::recovering(format!("the row of {sandbox}")))?
        };
        Ok(self.settle_activation(created, &options)?)
    }

    /// Takes a restore on, in one transaction of the sandbox's shard: reads the row, the attempt
    /// and the refusal it stands under and records the attempt, or how it was refused. False
    /// where a run of this tenancy already stands, which the row answers for.
    fn accept_restore(&self, request: &CreateRequest, lease: ArchivedLease) -> Result<bool> {
        let core = &self.core;
        let sandbox = request.sandbox_id;
        let now = core.now_ms();
        let accepted = core
            .store
            .shard_for(&sandbox)
            .write(WriterUse::Admission, |txn| {
                let row = txn.row(&sandbox)?;
                let attempt = txn.view().restore_attempt(&sandbox)?;
                let refusal = txn.view().restore_refusal(&sandbox)?;
                let verdict = accept(
                    row.as_deref(),
                    attempt.as_ref(),
                    refuses(refusal.as_ref(), lease.tenancy, now),
                    request,
                    lease,
                    now,
                );
                let failure = match &verdict {
                    Accept::Go => None,
                    Accept::Refused {
                        error,
                        record: true,
                    } => Some(ErrorRecord::of(error.as_ref()).to_text()),
                    Accept::Holds | Accept::Refused { record: false, .. } => return Ok(verdict),
                };
                txn.put_restore_attempt(&RestoreAttempt {
                    failure,
                    ..attempt_of(request, lease)
                })?;
                Ok(verdict)
            })
            .context(StoreSnafu)?;
        match accepted {
            Accept::Go => Ok(true),
            Accept::Holds => Ok(false),
            Accept::Refused { error, .. } => Err(*error),
        }
    }

    /// Resolves, fetches and starts a restore the node took on.
    fn restore_accepted<E>(
        &self,
        request: &mut CreateRequest,
        artifact_id: agentrun_identity::ArtifactId,
        options: &StartOptions,
        attempt: &AttemptGuard,
        resolve: impl FnOnce(Duration) -> std::result::Result<Option<PublishedClosure>, E>,
    ) -> std::result::Result<CreateOutcome, E>
    where
        E: From<EngineError> + ErrorExt,
    {
        let left = || attempt.deadline().saturating_duration_since(Instant::now());
        attempt.check()?;
        let remote = resolve(left())?;
        attempt.check()?;
        let sandbox = request.sandbox_id;
        let from_remote =
            |request: &mut CreateRequest, remote: &RemoteCheckpoint, disks: &[RemoteDisk]| {
                if remote.artifact_id != artifact_id {
                    return Err(EngineError::invalid(
                        "the restore names another checkpoint than its descriptor",
                    ));
                }
                request.budget = left();
                let cancel = attempt.cancel_flag();
                let sealing = self.fetch_unheld(request, remote, disks, options.roots, cancel)?;
                attempt.check()?;
                let created = self.create_entered(request, options, attempt);
                drop(sealing);
                created
            };
        let created = match remote {
            Some((remote, disks)) if !self.holds_checkpoint(&artifact_id) => {
                from_remote(request, &remote, &disks)
            }
            Some((remote, disks)) => match self.create_entered(request, options, attempt) {
                // The kept copy went between the check and the attempt, which holds it from
                // then on (a relief or the sweep of kept copies took it first): the restore
                // takes the publication it was handed.
                Err(error @ EngineError::ArtifactUnavailable { .. })
                    if !self.holds_checkpoint(&artifact_id) =>
                {
                    tracing::info!(
                        %sandbox,
                        artifact = %artifact_id,
                        %error,
                        "the kept copy went before its restore: the publication is fetched"
                    );
                    from_remote(request, &remote, &disks)
                }
                created => created,
            },
            None => self.create_entered(request, options, attempt),
        };
        Ok(created?)
    }

    /// Pauses the run of a restore whose sandbox stays paused.
    fn settle_activation(
        &self,
        created: CreateOutcome,
        options: &StartOptions,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        if !options.activation_pause || created.sandbox.state() != NodeState::Running {
            return Ok(created);
        }
        // A paused handoff's target: the run is paused again at once on its own checkpoint,
        // its archive delay armed; the sandbox stays paused. A sandbox of a tenant that archives
        // at once and was paused all the same was asked to stay on its node.
        let sandbox = created.sandbox.entry().sandbox_id;
        let operation = OperationId::new_create();
        let mutation = crate::entry::Mutation {
            operation_id: operation,
            digest: agentrun_identity::SemanticDigest::of_bytes(operation.to_string().as_bytes()),
            run: None,
        };
        let plan = core
            .row_any(&sandbox)?
            .filter(|entry| entry.record.archive_after_secs != Some(0))
            .and_then(|entry| crate::entry::archive::row_plan(core, &entry));
        let paused = self.pause_archived(
            sandbox,
            crate::entry::PauseRequest {
                mutation,
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
            plan,
        )?;
        Ok(CreateOutcome {
            sandbox: paused,
            ..created
        })
    }

    /// Records how an attempt ended that left no run. One that only waits for an image this node
    /// builds is forgotten instead: its caller asks again at the same tenancy, and a fence that
    /// arrives first refuses it.
    fn record_failed_restore<E: ErrorExt>(
        &self,
        request: &CreateRequest,
        lease: ArchivedLease,
        error: &E,
    ) {
        let sandbox = request.sandbox_id;
        let waits = error.is_retryable()
            && error.status_code() == StatusCode::Internal(InternalCode::ArtifactUnavailable);
        let written = self
            .core
            .store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| {
                let stands = txn
                    .live_row(&sandbox)
                    .is_some_and(|row| row.record.tenancy == lease.tenancy);
                if stands {
                    // The start's VM could not be proven dead: the row says so.
                    return Ok(());
                }
                if waits {
                    return txn.delete_restore_attempt(&sandbox).map(|_| ());
                }
                txn.put_restore_attempt(&RestoreAttempt {
                    failure: Some(ErrorRecord::of(error).to_text()),
                    ..attempt_of(request, lease)
                })
            });
        if let Err(error) = written {
            tracing::warn!(%sandbox, %error, "the end of a restore attempt was not recorded");
        }
    }

    /// Ends an attempt of `sandbox` that has written no row yet (at `tenancy`, or any): refuses
    /// its tenancy and records it failed. Answers whether one was under way.
    pub(crate) fn end_accepted_restore(
        &self,
        sandbox: SandboxId,
        tenancy: Option<Tenancy>,
        why: &str,
    ) -> Result<bool> {
        let shard = self.core.store.shard_for(&sandbox);
        let under_way = |attempt: Option<RestoreAttempt>| {
            attempt.filter(|attempt| {
                attempt.failure.is_none() && tenancy.is_none_or(|at| attempt.tenancy == at)
            })
        };
        // Most sandboxes have no attempt: no write is taken for them.
        let found = shard
            .read(|view| view.restore_attempt(&sandbox))
            .context(StoreSnafu)?;
        if under_way(found).is_none() {
            return Ok(false);
        }
        let keep_until = self.refused_until();
        let failure = ErrorRecord::new(InternalCode::Cancelled, why, false).to_text();
        shard
            .write(WriterUse::Refusal, |txn| {
                let Some(attempt) = under_way(txn.view().restore_attempt(&sandbox)?) else {
                    return Ok(false);
                };
                put_refusal(txn, sandbox, attempt.tenancy, keep_until)?;
                txn.put_restore_attempt(&RestoreAttempt {
                    failure: Some(failure),
                    ..attempt
                })?;
                Ok(true)
            })
            .context(StoreSnafu)
    }

    /// Until when a refusal written now stands: the latest lease the node admits.
    fn refused_until(&self) -> i64 {
        self.core
            .now_ms()
            .saturating_add(i64::try_from(LONGEST_LEASE.as_millis()).unwrap_or(i64::MAX))
    }

    /// Fences the archived restores of `sandbox` at `tenancy` or below. Where a run or an attempt
    /// of that tenancy stands it says so and refuses nothing; else it records the refusal until
    /// the latest lease the node admits. The records are read and the refusal written in one
    /// transaction, so no restore is taken on between the two.
    pub fn fence_restore(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<FenceOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let keep_until = self.refused_until();
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Refusal, |txn| {
                let row = txn.row(&sandbox)?;
                let attempt = txn.view().restore_attempt(&sandbox)?;
                let outcome = match judge(row.as_deref(), attempt.as_ref(), false, tenancy) {
                    RestoreStatus::Running => return Ok(FenceOutcome::Restored),
                    RestoreStatus::Restoring => return Ok(FenceOutcome::Restoring),
                    RestoreStatus::Failed => FenceOutcome::Failed,
                    RestoreStatus::Unknown => FenceOutcome::Fenced,
                };
                put_refusal(txn, sandbox, tenancy, keep_until)?;
                Ok(outcome)
            })
            .context(StoreSnafu)
    }

    /// Records a refusal of every restore of `sandbox` at `tenancy` or below until the latest
    /// lease the node admits.
    fn refuse_restores(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<()> {
        let keep_until = self.refused_until();
        self.core
            .store
            .shard_for(&sandbox)
            .write(WriterUse::Refusal, |txn| {
                put_refusal(txn, sandbox, tenancy, keep_until)
            })
            .context(StoreSnafu)
    }

    /// Discards the run of `sandbox` at `tenancy` and `execution`, whose anchor moved on: a
    /// running restore of exactly that run is cancelled; a run the node holds that is not that
    /// one, or whose handoff decides its end, is `stale`; otherwise its tenancy is refused and
    /// the run killed under the internal kill of that run, which a repeat finds again.
    pub fn discard_superseded_run(
        &self,
        sandbox: SandboxId,
        tenancy: Tenancy,
        execution: ExecutionId,
    ) -> Result<DiscardOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let restoring = core.row_any(&sandbox)?.is_some_and(|row| {
            row.state == NodeState::Restoring && is_run(&row, tenancy, execution)
        });
        let cancelled = restoring && core.attempts.cancel(&sandbox, Cancels::Run(execution));
        self.end_superseded(sandbox, tenancy, execution, cancelled)
    }

    /// Ends what the node holds of a superseded run. `cancelled` says that this discard cancelled
    /// the run's restore: that one may end at any moment from then on, and its end is the
    /// discard's own wherever it is found.
    fn end_superseded(
        &self,
        sandbox: SandboxId,
        tenancy: Tenancy,
        execution: ExecutionId,
        cancelled: bool,
    ) -> Result<DiscardOutcome> {
        let core = &self.core;
        // A restore of that tenancy still fetches: it ends before it writes a row.
        if self.end_accepted_restore(sandbox, Some(tenancy), "its sandbox runs elsewhere")? {
            core.attempts.cancel(&sandbox, Cancels::Run(execution));
            return Ok(DiscardOutcome::Discarded);
        }
        let kill = InternalKill::DiscardSupersededRun {
            tenancy: tenancy.0,
            execution,
        };
        let operation = OperationId::internal_kill(&kill, sandbox);
        let held = core.row_any(&sandbox)?;
        let Some(row) = held.filter(|row| row.state != NodeState::Ended) else {
            // The cancelled restore was faster than this read. Its row names no run any more.
            if cancelled {
                self.refuse_restores(sandbox, tenancy)?;
                return Ok(DiscardOutcome::Discarded);
            }
            // A repeat of a discard that ended the run answers as the first did.
            return Ok(if core.operation(&sandbox, &operation)?.is_some() {
                DiscardOutcome::Discarded
            } else {
                DiscardOutcome::AlreadyEnded
            });
        };
        if !is_run(&row, tenancy, execution) {
            return Ok(DiscardOutcome::Stale);
        }
        if self
            .archive_stage(&sandbox)?
            .is_some_and(|(_, handoff)| handoff.is_some())
        {
            return Ok(DiscardOutcome::Stale);
        }
        self.refuse_restores(sandbox, tenancy)?;
        let mutation = crate::entry::Mutation {
            operation_id: operation,
            digest: kill.request_digest(sandbox),
            run: Some(execution),
        };
        match self.kill_as(sandbox, mutation, KillCause::Superseded) {
            Ok(_) => Ok(DiscardOutcome::Discarded),
            Err(EngineError::StaleRun { .. }) => Ok(DiscardOutcome::Stale),
            Err(
                EngineError::NotHeld { .. }
                | EngineError::Ended { .. }
                | EngineError::NotFound { .. },
            ) => Ok(if cancelled {
                // The cancelled restore ended before the kill had its lock.
                DiscardOutcome::Discarded
            } else {
                DiscardOutcome::AlreadyEnded
            }),
            Err(error) => Err(error),
        }
    }

    /// The status of an archived restore of `sandbox` at `tenancy`, from the records of its
    /// shard over one snapshot.
    pub fn restore_status(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<RestoreStatus> {
        let core = &self.core;
        core.check_alive()?;
        let now = core.now_ms();
        core.store
            .shard_for(&sandbox)
            .read(|view| {
                let row = view.row(&sandbox)?;
                let attempt = view.restore_attempt(&sandbox)?;
                let refusal = view.restore_refusal(&sandbox)?;
                let refused = refuses(refusal.as_ref(), tenancy, now);
                Ok(judge(row.as_ref(), attempt.as_ref(), refused, tenancy))
            })
            .context(StoreSnafu)
    }
}

#[cfg(test)]
#[path = "unarchive.test.rs"]
mod tests;
