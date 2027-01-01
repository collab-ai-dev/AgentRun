//! The node's side of an archive: a paused sandbox's checkpoint made durable in the origin and
//! committed as the sandbox's archive in the control store.
//!
//! The node database's `archives` table holds one archive per paused sandbox, written with the
//! seal's record of the checkpoint. Each archive moves through its stages: `due` (waiting for its
//! delay), `publishing` (its checkpoint's publication job runs), `committing` (the row is
//! `archiving`, and `archives:commit` may have been sent) and `abandoning` (the attempt is
//! settled by `archives:abandon`). Only a decoded answer moves it on: `committed` ends the row and
//! keeps the checkpoint as a refetchable copy; `superseded` ends the archive with the sandbox
//! paused; `deleted` kills the sandbox; `abandoned` ends an operation's archive (which is told
//! why) and arms a fresh attempt of the node's own; `expired` is settled through an abandon. A
//! transport error is sent again after 2 s, doubling to 300 s. A local resume settles the
//! archive first, on the node.

use std::time::{Duration, Instant};

use agentrun_error::{BoxError, ErrorExt as _};
use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_node_store::{
    ArchiveClass, ArchiveRow, BodyCodec, FailureReportRow, KeptCopyRow, NodeState, SandboxEntry,
    WriterUse,
};
use agentrun_publication::{EncodeOrder, StepClass};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

pub use crate::engine::{ArchiveOwner, ArchivePlan};
use crate::engine::{Core, Engine, HandoffRecord, SandboxGuard};
use crate::entry::archive_tasks::LOOK;
use crate::entry::failures;
use crate::entry::handoff::{HandoffFailure, HandoffOutcome, Owed};
use crate::entry::publish::{JobPhase, PublicationKind, PublicationOrder};
use crate::entry::{end_run, ended_draft};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::kp;
use crate::metrics::{ArchiveWake, HandoffPhase, METRICS};
use crate::subsystems::{ArchiveAnswer, ArchiveAttempt};

/// The table an archive's record is encoded for.
const TABLE: &str = "archives";

/// The archives one pass looks at.
pub(crate) const PASS: usize = 64;
/// The wait before the cell is asked again about a kept copy that it still needs, or of which it
/// said nothing.
const ASK_AGAIN_MS: i64 = 600_000;

/// The steps an archive takes in one turn: a commit refused and then settled, each step after
/// the last with no pause.
const STEPS: usize = 4;

/// How long an answer of the control store waits for the sandbox's lock, which a call that came
/// meanwhile holds. An answer that is given up is asked for again under the same attempt.
const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// An archive's stage, as its row names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArchiveStage {
    /// Waiting for the archive delay.
    Due,
    /// The checkpoint's objects go to the origin.
    Publishing,
    /// `archives:commit` may have been sent; the row is `archiving`.
    Committing,
    /// The attempt is settled by `archives:abandon`.
    Abandoning,
}

impl ArchiveStage {
    /// The stage's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ArchiveStage::Due => "due",
            ArchiveStage::Publishing => "publishing",
            ArchiveStage::Committing => "committing",
            ArchiveStage::Abandoning => "abandoning",
        }
    }

    fn read(text: &str) -> ArchiveStage {
        match text {
            "due" => ArchiveStage::Due,
            "publishing" => ArchiveStage::Publishing,
            "abandoning" => ArchiveStage::Abandoning,
            // An unknown stage may have sent its commit: it is settled as one that did.
            _ => ArchiveStage::Committing,
        }
    }
}

/// An archive's record beside its row's columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveRecord {
    owner: ArchiveOwner,
    /// The pause that sealed the checkpoint.
    operation_id: OperationId,
    tenancy: u64,
    /// The attempt's `commit_not_after`; 0 before the attempt starts.
    #[serde(default)]
    commit_not_after_ms: i64,
    /// The publication's operation of this attempt.
    #[serde(default)]
    publication: Option<OperationId>,
    /// The wait before the last step that failed is taken again: it doubles until a step of
    /// the archive succeeds.
    #[serde(default)]
    backoff_ms: u64,
    /// The commit was refused for copies a condemnation took, and the publication stores new
    /// ones. The archive stays `committing`: an earlier copy of the commit may still land, so
    /// only the store's word ends the attempt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    recopying: bool,
    /// The handoff the archive commits, where it commits one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handoff: Option<HandoffRecord>,
}

/// An archive as its row holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Archive {
    sandbox: SandboxId,
    artifact: ArtifactId,
    stage: ArchiveStage,
    attempt: u32,
    next_at_ms: i64,
    record: ArchiveRecord,
}

impl Archive {
    fn of(row: &ArchiveRow) -> Result<Archive> {
        Ok(Archive {
            sandbox: row.sandbox_id,
            artifact: row.artifact_id,
            stage: ArchiveStage::read(&row.stage),
            attempt: row.attempt,
            next_at_ms: row.next_at_ms,
            record: row.body.decode(TABLE).context(StoreSnafu)?,
        })
    }

    fn row(&self) -> Result<ArchiveRow> {
        Ok(ArchiveRow {
            sandbox_id: self.sandbox,
            artifact_id: self.artifact,
            stage: self.stage.as_str().to_owned(),
            attempt: self.attempt,
            next_at_ms: self.next_at_ms,
            body: BodyCodec::json(TABLE, &self.record).context(StoreSnafu)?,
            class: if self.record.handoff.is_some() {
                ArchiveClass::Handoff
            } else {
                ArchiveClass::Archive
            },
        })
    }

    /// What the operation that owns the archive is told of its end for `reason`; none where the
    /// archive is the node's own.
    fn failure(&self, reason: &str, now_ms: i64) -> Result<Option<FailureReportRow>> {
        (self.record.owner == ArchiveOwner::Operation)
            .then(|| failures::of_archive(self.record.operation_id, self.sandbox, reason, now_ms))
            .transpose()
    }

    /// When the archive looks at its publication again by itself: the publication's end wakes
    /// it, and the attempt's deadline ends the wait.
    fn look_at(&self, now_ms: i64) -> i64 {
        let look = i64::try_from(LOOK.as_millis()).unwrap_or(i64::MAX);
        let deadline = self.record.commit_not_after_ms.saturating_add(1);
        now_ms.saturating_add(look).min(deadline.max(now_ms + 1))
    }

    fn attempt<D: Driver + 'static>(&self, engine: &Engine<D>) -> ArchiveAttempt {
        let status = engine.publication_status(self.artifact).ok().flatten();
        ArchiveAttempt {
            sandbox: self.sandbox,
            artifact: self.artifact,
            tenancy: self.record.tenancy,
            attempt: self.attempt,
            operation: (self.record.owner == ArchiveOwner::Operation)
                .then_some(self.record.operation_id),
            commit_not_after_ms: self.record.commit_not_after_ms,
            location: status.as_ref().and_then(|status| status.location.clone()),
            copies: status
                .as_ref()
                .map(|status| status.copies.clone())
                .unwrap_or_default(),
            held_root: status.as_ref().and_then(|status| status.held_root.clone()),
            manifest_digest: status
                .as_ref()
                .and_then(|status| status.content.as_ref())
                .map(|content| content.manifest_digest),
            handoff: self.record.handoff.clone(),
        }
    }
}

/// The archive a node's own pause of `entry` owes: the node's own, after the row's delay, where
/// the row names an archive target other than `none` and a delay, and the node has a control
/// store to commit it to; none otherwise. A guest that no archive can hold rests on its node all
/// the same: its tenant's delay is every sandbox's, and it would never sleep. A delay of 0 still
/// leaves traffic a second to wake the sandbox, which then meets a paused one and no commit under
/// way.
pub(crate) fn row_plan<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
) -> Option<ArchivePlan> {
    let target = entry.record.archive_target.as_deref()?;
    let archives =
        || (core.guest_profile()).admits(agentrun_artifact_format::GuestOperation::Archive);
    if target.is_empty() || target == "none" || !core.archives.available() || !archives() {
        return None;
    }
    entry
        .record
        .archive_after_secs
        .map(|delay_secs| ArchivePlan {
            owner: ArchiveOwner::Node,
            delay_secs: delay_secs.max(1),
        })
}

/// The archive row a seal writes beside its checkpoint's record.
pub(crate) fn archive_row(
    sandbox: SandboxId,
    artifact: ArtifactId,
    operation: OperationId,
    tenancy: u64,
    plan: ArchivePlan,
    handoff: Option<HandoffRecord>,
    now_ms: i64,
) -> Result<ArchiveRow> {
    Archive {
        sandbox,
        artifact,
        stage: ArchiveStage::Due,
        attempt: 1,
        next_at_ms: now_ms.saturating_add(
            i64::try_from(plan.delay_secs.saturating_mul(1_000)).unwrap_or(i64::MAX),
        ),
        record: ArchiveRecord {
            owner: plan.owner,
            operation_id: operation,
            tenancy,
            commit_not_after_ms: 0,
            publication: None,
            backoff_ms: 0,
            recopying: false,
            handoff,
        },
    }
    .row()
}

/// What one pass of the archives did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArchiveReport {
    /// Archives whose publication started.
    pub started: usize,
    /// Archives committed: their sandboxes ended archived.
    pub committed: usize,
    /// Archives ended without a commit.
    pub ended: usize,
    /// Calls a transport error failed, to be sent again.
    pub retried: usize,
}

/// Where a turn of an archive left it.
#[derive(Debug)]
pub(crate) enum Driven {
    /// It waits for its time or for the end of its publication, or it is gone.
    Rests,
    /// More of it is due at once.
    Again,
    /// It is due and its step changed nothing: the next one waits a moment.
    Paced,
    /// A handoff rolled back whose guest's checkpoint restore is owed, for a reason.
    Owed(Box<ArchiveAttempt>, &'static str),
}

/// What the control store is asked of an archive's attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// To commit the archive.
    Commit,
    /// To commit the handoff: the call lasts as long as the target's import.
    Handoff,
    /// To abandon the attempt.
    Abandon,
}

/// A call to the control store that an archive's next step waits for.
struct Asked {
    /// The archive as its row stands: the answer is of no other.
    archive: Archive,
    attempt: ArchiveAttempt,
    ask: Ask,
    /// When it was asked, Unix milliseconds.
    at_ms: i64,
}

/// Where one step left an archive.
enum Stepped {
    /// It did what it could, and its row says what comes next.
    Went,
    /// The control store is asked next.
    Asks(Box<Asked>),
    /// The answer was of a sandbox or an archive that ended or changed while the call was out.
    Overtaken,
    /// A handoff rolled back whose guest's checkpoint restore is owed, for a reason.
    Owed(Box<ArchiveAttempt>, &'static str),
}

/// Where a paused sandbox's archive stands, as the disk's relief judges it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArchiveStanding {
    /// It waits out its tenant's delay: stage `due`, first attempt, no handoff, not yet due.
    Delayed,
    /// It is under way: publishing, committing, waiting out a failure's backoff, or due now.
    UnderWay,
}

impl Archive {
    fn standing(&self, now_ms: i64) -> ArchiveStanding {
        if self.stage == ArchiveStage::Due
            && self.attempt == 1
            && self.record.handoff.is_none()
            && self.record.commit_not_after_ms == 0
            && self.next_at_ms > now_ms
        {
            ArchiveStanding::Delayed
        } else {
            ArchiveStanding::UnderWay
        }
    }
}

/// Where the archive of each sandbox that has one stands at `now_ms`, read at once.
pub(crate) fn archive_standings<D: Driver + 'static>(
    core: &Core<D>,
    now_ms: i64,
) -> Result<ahash::AHashMap<SandboxId, ArchiveStanding>> {
    core.store
        .node()
        .read(|view| view.archives())
        .context(StoreSnafu)?
        .iter()
        .map(|row| Ok((row.sandbox_id, Archive::of(row)?.standing(now_ms))))
        .collect()
}

/// The sandbox whose archive left the kept copy `copy`, as its body names it.
pub(crate) fn kept_copy_sandbox(copy: &KeptCopyRow) -> Option<SandboxId> {
    copy.body
        .decode::<serde_json::Value>("kept_copies")
        .ok()?
        .get("sandbox_id")?
        .as_str()?
        .parse()
        .ok()
}

/// Sets the delayed archive of `sandbox` due now, so the next pass of the archives starts it:
/// answers whether it was brought forward. One under way, or none, is left as it is.
pub(crate) fn bring_forward<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
    now_ms: i64,
) -> Result<bool> {
    let Some(mut archive) = read_archive(core, sandbox)? else {
        return Ok(false);
    };
    if archive.standing(now_ms) != ArchiveStanding::Delayed {
        return Ok(false);
    }
    archive.next_at_ms = now_ms;
    write_archive(core, &archive)?;
    core.archive_tasks.wake.notify(*sandbox);
    Ok(true)
}

/// Whether a commit of `sandbox`'s run may have been sent to the control store: of its archive or
/// its handoff, whose outcome nobody has decoded, or of a replica.
pub(crate) fn commit_may_land<D: Driver + 'static>(core: &Core<D>, sandbox: &SandboxId) -> bool {
    let read = core
        .store
        .node()
        .read(|view| Ok((view.archive(sandbox)?, view.replica(sandbox)?)));
    let (archive, replica) = match read {
        Ok(rows) => rows,
        Err(error) => {
            // A question too many to the control store is better than an anchor left behind.
            tracing::warn!(%sandbox, %error, "an ended run's commits do not read");
            return true;
        }
    };
    let undecided = archive.is_some_and(|row| {
        matches!(
            ArchiveStage::read(&row.stage),
            ArchiveStage::Committing | ArchiveStage::Abandoning
        )
    });
    undecided || replica.is_some_and(|row| crate::entry::replica::may_have_committed(&row))
}

/// Whether `sandbox` has an archive already, which the pause `operation` then waits for.
///
/// An archived pause of a sandbox whose node owes its own archive takes that one over: the
/// archive starts now in place of after its delay, and its commit ends the operation. Once the
/// node's own commit may have been sent the operation cannot be named in it any more, so the
/// pause is refused until that attempt is settled.
pub(crate) fn taken_over<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    plan: &ArchivePlan,
    operation: OperationId,
) -> Result<bool> {
    let Some(mut archive) = read_archive(core, &sandbox)? else {
        return Ok(false);
    };
    if plan.owner != ArchiveOwner::Operation || archive.record.operation_id == operation {
        return Ok(true);
    }
    match (archive.record.owner, archive.stage) {
        (ArchiveOwner::Node, ArchiveStage::Due | ArchiveStage::Publishing) => {
            archive.record.owner = ArchiveOwner::Operation;
            archive.record.operation_id = operation;
            if archive.stage == ArchiveStage::Due {
                archive.next_at_ms = core.now_ms();
            }
            write_archive(core, &archive)?;
            core.archive_tasks.wake.notify(sandbox);
            Ok(true)
        }
        // Another operation's archive, or one that may have committed: the pause cannot be
        // the one that the commit ends.
        _ => Err(EngineError::ArchiveSettling {
            sandbox,
            reason: "another archive of the sandbox is under way".to_owned(),
            location: snafu::location!(),
        }),
    }
}

fn read_archive<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
) -> Result<Option<Archive>> {
    core.store
        .node()
        .read(|view| view.archive(sandbox))
        .context(StoreSnafu)?
        .map(|row| Archive::of(&row))
        .transpose()
}

fn write_archive<D: Driver + 'static>(core: &Core<D>, archive: &Archive) -> Result<()> {
    let row = archive.row()?;
    core.check_alive()?;
    kp::before_commit(&archive.record.operation_id);
    core.store
        .node()
        .write(WriterUse::StepRecords, |txn| txn.put_archive(&row))
        .context(StoreSnafu)?;
    kp::after_commit(&archive.record.operation_id);
    Ok(())
}

fn delete_archive<D: Driver + 'static>(core: &Core<D>, archive: &Archive) -> Result<()> {
    end_archive(core, archive, None)
}

/// Ends the archive's row, and owes `failure` from the same write on: whoever waits for the
/// commit is told, whatever becomes of this process.
fn end_archive<D: Driver + 'static>(
    core: &Core<D>,
    archive: &Archive,
    failure: Option<FailureReportRow>,
) -> Result<()> {
    core.check_alive()?;
    kp::before_commit(&archive.record.operation_id);
    core.store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            if let Some(failure) = &failure {
                txn.put_failure_report(failure)?;
            }
            txn.delete_archive(&archive.sandbox)
        })
        .context(StoreSnafu)?;
    kp::after_commit(&archive.record.operation_id);
    if failure.is_some() {
        core.archive_tasks.wake.nudge();
    }
    Ok(())
}

/// Moves a paused row to `archiving` or back.
fn set_state<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    operation: &OperationId,
    state: NodeState,
) -> Result<()> {
    if entry.state == state {
        return Ok(());
    }
    let mut draft = entry.to_draft();
    draft.state = state;
    draft.updated_at_ms = core.now_ms();
    core.commit(
        operation,
        WriterUse::Step,
        entry.sandbox_id,
        Some(draft),
        &[],
        None,
    )?;
    Ok(())
}

/// The publication order of an archive's checkpoint: its closure published as it lies. A
/// handoff's takes the handoff class, ahead of every background job.
fn order(archive: &Archive, operation: OperationId) -> PublicationOrder {
    let class = if archive.record.handoff.is_some() {
        StepClass::Handoff
    } else {
        StepClass::Background
    };
    PublicationOrder {
        artifact_id: archive.artifact,
        operation_id: operation,
        kind: PublicationKind::Archive,
        encode: EncodeOrder {
            artifact_id: archive.artifact,
            operation_id: operation,
            artifact: None,
            memory: None,
            disk: None,
            written_drives: Vec::new(),
            tools: None,
            class,
        },
    }
}

fn backoff<D: Driver + 'static>(core: &Core<D>, archive: &mut Archive, now: i64) {
    let first = u64::try_from(core.settings.archive_retry_first.as_millis()).unwrap_or(u64::MAX);
    let most = u64::try_from(core.settings.archive_retry_max.as_millis()).unwrap_or(u64::MAX);
    let wait = if archive.record.backoff_ms == 0 {
        first
    } else {
        archive.record.backoff_ms.saturating_mul(2).min(most)
    };
    archive.record.backoff_ms = wait;
    archive.next_at_ms = now.saturating_add(i64::try_from(wait).unwrap_or(i64::MAX));
}

fn observe(phase: HandoffPhase, took: Duration) {
    let phases = METRICS.handoff_phase_seconds.with(phase);
    phases.observe_duration(took);
}

/// Counts a publication found ended at the archive's own look, where its end was to name it.
fn missed_wake(early: bool) {
    if !early {
        METRICS.archive_wakes_total.with(ArchiveWake::Missed).inc();
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// One pass of the archives on the caller's thread: each archive that is due, or that an
    /// event named, goes as far as it goes without waiting, under its sandbox's lock; a sandbox
    /// another call holds is passed over until the next pass. The background loop steps each on a
    /// thread of its own instead.
    pub fn run_archives(&self) -> ArchiveReport {
        let core = &self.core;
        let mut report = ArchiveReport::default();
        if core.check_alive().is_err() || core.gate.in_inventory() {
            return report;
        }
        for sandbox in core.mobility.going_back() {
            let went = {
                let Some(_lock) = core.locks.try_acquire(sandbox) else {
                    continue;
                };
                self.go_back_again(sandbox)
            };
            self.went_back(sandbox, went);
        }
        let now = core.now_ms();
        let due = core.store.node().read(|view| {
            let mut due = Vec::new();
            for class in ArchiveClass::ALL {
                due.extend(view.archives_due(class, now, PASS)?);
            }
            Ok(due)
        });
        let due = match due {
            Ok(due) => due,
            Err(error) => {
                tracing::warn!(%error, "the archives do not read");
                return report;
            }
        };
        let mut sandboxes: Vec<SandboxId> = due.iter().map(|row| row.sandbox_id).collect();
        for named in core.archive_tasks.wake.take() {
            if !sandboxes.contains(&named) {
                sandboxes.push(named);
            }
        }
        for sandbox in sandboxes {
            let driven = {
                let Some(lock) = core.locks.try_acquire(sandbox) else {
                    core.archive_tasks.wake.keep(sandbox);
                    continue;
                };
                self.drive_archive(&sandbox, lock, &mut report)
            };
            match driven {
                Ok(Driven::Owed(attempt, reason)) => self.settle_rollback(&attempt, reason),
                Ok(Driven::Again) => core.archive_tasks.wake.keep(sandbox),
                Ok(Driven::Rests | Driven::Paced) => {}
                Err(error) => tracing::warn!(%sandbox, %error, "an archive's step failed"),
            }
        }
        self.report_failures();
        report
    }

    /// Takes the archive of `sandbox` as far as it goes without waiting: an answer leads to the
    /// next call with no pause. `lock` is the sandbox's: it is let go for each call to the
    /// control store, which may last as long as a target's import, so that a kill waits for none.
    pub(crate) fn drive_archive(
        &self,
        sandbox: &SandboxId,
        mut lock: SandboxGuard,
        report: &mut ArchiveReport,
    ) -> Result<Driven> {
        let core = &self.core;
        let mut before = None;
        for _ in 0..STEPS {
            let row = core
                .store
                .node()
                .read(|view| view.archive(sandbox))
                .context(StoreSnafu)?;
            let Some(row) = row else {
                return Ok(Driven::Rests);
            };
            if let Some(stage) = before.replace(row.stage.clone()) {
                if row.next_at_ms > core.now_ms() {
                    return Ok(Driven::Rests);
                }
                if stage == row.stage {
                    return Ok(Driven::Paced);
                }
            }
            let mut stepped = self.step_archive(&row, report)?;
            if let Stepped::Asks(asked) = stepped {
                drop(lock);
                let answered = self.ask(&asked);
                lock = match core.locks.acquire_within(*sandbox, ANSWER_WAIT) {
                    Some(lock) => lock,
                    None => return Ok(Driven::Again),
                };
                stepped = self.settle_asked(*asked, answered, report)?;
            }
            match stepped {
                Stepped::Owed(attempt, reason) => return Ok(Driven::Owed(attempt, reason)),
                Stepped::Overtaken => before = None,
                Stepped::Went | Stepped::Asks(_) => {}
            }
        }
        drop(lock);
        Ok(Driven::Again)
    }

    /// Asks the control store, with no lock held.
    fn ask(&self, asked: &Asked) -> std::result::Result<ArchiveAnswer, BoxError> {
        let archives = &self.core.archives;
        let operation = &asked.archive.record.operation_id;
        match asked.ask {
            Ask::Commit => archives.commit(&asked.attempt),
            Ask::Handoff => {
                let sent = Instant::now();
                let answered = archives.handoff(&asked.attempt);
                observe(HandoffPhase::Commit, sent.elapsed());
                kp::kp_h4(operation);
                answered
            }
            Ask::Abandon => {
                let answered = archives.abandon(&asked.attempt);
                if asked.archive.record.handoff.is_some() {
                    kp::kp_h5(operation);
                }
                answered
            }
        }
    }

    /// Acts on what the control store answered, or on its silence, under the sandbox's lock
    /// again. A kill or a resume may have come meanwhile: the answer then changes nothing, as one
    /// that was lost, and the archive's next step ends what is left of it.
    fn settle_asked(
        &self,
        asked: Asked,
        answered: std::result::Result<ArchiveAnswer, BoxError>,
        report: &mut ArchiveReport,
    ) -> Result<Stepped> {
        let core = &self.core;
        core.check_alive()?;
        let mut archive = asked.archive;
        let stands = read_archive(core, &archive.sandbox)?.as_ref() == Some(&archive);
        let entry = core
            .row_any(&archive.sandbox)?
            .filter(|entry| matches!(entry.state, NodeState::Paused | NodeState::Archiving));
        let Some(entry) = entry.filter(|_| stands) else {
            tracing::info!(sandbox = %archive.sandbox, ask = ?asked.ask, "the control store answered for an archive that ended or changed meanwhile");
            return Ok(Stepped::Overtaken);
        };
        if archive.record.handoff.is_some() {
            return self.settle_handoff(&entry, archive, asked.ask, asked.at_ms, answered, report);
        }
        match answered {
            Ok(answer) => self.settle_answer(&entry, archive, answer, report)?,
            Err(error) => {
                tracing::info!(sandbox = %archive.sandbox, %error, "an archive call is sent again");
                // The wait counts from the failure: a call that ran to its timeout is not sent
                // again at once.
                backoff(core, &mut archive, core.now_ms());
                write_archive(core, &archive)?;
                report.retried += 1;
            }
        }
        Ok(Stepped::Went)
    }

    /// The archive row of `sandbox`: its stage and the handoff it commits, where it has one.
    pub(crate) fn archive_stage(
        &self,
        sandbox: &SandboxId,
    ) -> Result<Option<(ArchiveStage, Option<HandoffRecord>)>> {
        Ok(read_archive(&self.core, sandbox)?
            .map(|archive| (archive.stage, archive.record.handoff.clone())))
    }

    /// The end of another try to run a held VM again, its sandbox's lock let go.
    pub(crate) fn went_back(&self, sandbox: SandboxId, went: Result<bool>) {
        match went {
            Ok(true) => {
                self.restore_after_rollback(sandbox);
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%sandbox, %error, "a held VM waits for its rollback"),
        }
    }

    /// Owes the migration of `attempt` the end of its handoff.
    pub(crate) fn tell_handoff(&self, attempt: &ArchiveAttempt, failure: HandoffFailure) {
        if let Some(handoff) = &attempt.handoff {
            let migration = OperationId::from_uuid(handoff.migration);
            failures::owe_handoff(&self.core, migration, attempt.sandbox, failure);
        }
    }

    fn step_archive(&self, row: &ArchiveRow, report: &mut ArchiveReport) -> Result<Stepped> {
        let core = &self.core;
        let mut archive = Archive::of(row)?;
        let now = core.now_ms();
        let entry = core.row_any(&archive.sandbox)?;
        if entry
            .as_ref()
            .is_some_and(|entry| entry.state == NodeState::Pausing)
        {
            // The pause it is of is recorded and its row is not committed yet: it is no archive
            // of a sandbox that ended.
            return Ok(Stepped::Went);
        }
        let Some(entry) =
            entry.filter(|entry| matches!(entry.state, NodeState::Paused | NodeState::Archiving))
        else {
            // The sandbox ended: an archive whose commit may have landed keeps its copy.
            if matches!(
                archive.stage,
                ArchiveStage::Committing | ArchiveStage::Abandoning
            ) {
                self.keep_copy(&archive)?;
            }
            let failure = if let Some(handoff) = &archive.record.handoff {
                self.end_held(&archive.sandbox, archive.record.operation_id);
                // Its migration would wait for a commit that cannot come. Where the commit came
                // all the same, the store has ended the migration with the sandbox.
                let failure = HandoffFailure {
                    reason: "sandbox_ended",
                    outcome: HandoffOutcome::Ended,
                };
                let migration = OperationId::from_uuid(handoff.migration);
                let owed = failures::of_handoff(migration, archive.sandbox, failure, now)?;
                Some(owed)
            } else {
                archive.failure("sandbox_ended", now)?
            };
            self.cancel_archive_publication(&archive);
            end_archive(core, &archive, failure)?;
            report.ended += 1;
            return Ok(Stepped::Went);
        };
        // Named by an event, not by its time: only the end of its publication, and of its
        // sandbox above, are events to it. A delay and a wait after a failure run out first.
        let early = archive.next_at_ms > now;
        if early && archive.stage != ArchiveStage::Publishing && !archive.record.recopying {
            return Ok(Stepped::Went);
        }
        if archive.record.handoff.is_some() {
            return self.step_handoff(&entry, archive, early, report);
        }
        match archive.stage {
            ArchiveStage::Due => {
                if archive.record.commit_not_after_ms == 0 {
                    archive.record.commit_not_after_ms = now.saturating_add(
                        i64::try_from(core.settings.publication_deadline.as_millis())
                            .unwrap_or(i64::MAX),
                    );
                }
                let operation = OperationId::new_create();
                // A fresh attempt publishes anew, above every fence of the last.
                let started = crate::entry::capture_mounts::stores_hold(core, archive.sandbox)
                    .and_then(|()| self.start_publication(&archive, operation));
                if let Err(error) = started {
                    core.check_alive()?;
                    let lasts = now < archive.record.commit_not_after_ms;
                    tracing::warn!(sandbox = %archive.sandbox, artifact = %archive.artifact, %error, "an archive's publication did not start");
                    if !(error.is_retryable() && lasts) {
                        self.attempt_failed(&entry, archive, "publication_failed", report)?;
                        return Ok(Stepped::Went);
                    }
                    // The attempt keeps its deadline: what stops the start may pass before it.
                    backoff(core, &mut archive, core.now_ms());
                    write_archive(core, &archive)?;
                    report.retried += 1;
                    return Ok(Stepped::Went);
                }
                archive.record.publication = Some(operation);
                archive.stage = ArchiveStage::Publishing;
                archive.next_at_ms = archive.look_at(now);
                write_archive(core, &archive)?;
                report.started += 1;
            }
            ArchiveStage::Publishing => {
                if now > archive.record.commit_not_after_ms {
                    // An expired attempt that still publishes has its publication cancelled.
                    self.cancel_archive_publication(&archive);
                    archive.stage = ArchiveStage::Abandoning;
                    archive.next_at_ms = now;
                    write_archive(core, &archive)?;
                    return Ok(Stepped::Went);
                }
                let status = self.publication_status(archive.artifact)?;
                match status.map(|status| status.phase) {
                    Some(JobPhase::Published) => {
                        missed_wake(early);
                        set_state(
                            core,
                            &entry,
                            &archive.record.operation_id,
                            NodeState::Archiving,
                        )?;
                        archive.stage = ArchiveStage::Committing;
                        archive.next_at_ms = now;
                        archive.record.backoff_ms = 0;
                        write_archive(core, &archive)?;
                    }
                    Some(JobPhase::Failed | JobPhase::Cancelled | JobPhase::Ready) | None => {
                        self.attempt_failed(&entry, archive, "publication_failed", report)?;
                    }
                    Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) => {
                        // The end of the job wakes the archive.
                        if !early {
                            archive.next_at_ms = archive.look_at(now);
                            write_archive(core, &archive)?;
                        }
                    }
                }
            }
            ArchiveStage::Committing | ArchiveStage::Abandoning => {
                if !self.copies_stored(&mut archive, early)? {
                    return Ok(Stepped::Went);
                }
                let ask = if archive.stage == ArchiveStage::Committing {
                    Ask::Commit
                } else {
                    Ask::Abandon
                };
                return Ok(self.asks(archive, ask, now));
            }
        }
        Ok(Stepped::Went)
    }

    /// The call to the control store that the archive's step comes to at `now`.
    fn asks(&self, archive: Archive, ask: Ask, now: i64) -> Stepped {
        Stepped::Asks(Box::new(Asked {
            attempt: archive.attempt(self),
            archive,
            ask,
            at_ms: now,
        }))
    }

    /// A commit was refused for copies a condemnation took of the objects `stale`: the archive
    /// waits, under the same attempt, for the publication to store new ones. Where nothing can
    /// store them the attempt is abandoned.
    fn await_new_copies(
        &self,
        mut archive: Archive,
        stale: &[agentrun_artifact_format::ObjectName],
    ) -> Result<()> {
        let core = &self.core;
        let now = core.now_ms();
        // The archive waits before the send is owed: a stop between the two finds a publication
        // that stands published, and its commit is refused, and repaired, once more.
        archive.record.recopying = true;
        archive.next_at_ms = archive.look_at(now);
        write_archive(core, &archive)?;
        if self.publication_stale(archive.artifact, stale)? {
            return Ok(());
        }
        archive.record.recopying = false;
        archive.stage = ArchiveStage::Abandoning;
        archive.next_at_ms = now;
        write_archive(core, &archive)
    }

    /// Whether the archive's next call may be sent: at once, but after a commit that was
    /// refused for copies a condemnation took. That one waits for the publication to store new
    /// ones, and the attempt is abandoned where it ends without, or past its deadline.
    fn copies_stored(&self, archive: &mut Archive, early: bool) -> Result<bool> {
        if !archive.record.recopying {
            return Ok(true);
        }
        let core = &self.core;
        let now = core.now_ms();
        let phase = self.publication_status(archive.artifact)?.map(|s| s.phase);
        let expired = now > archive.record.commit_not_after_ms;
        match phase {
            Some(JobPhase::Published) if !expired => missed_wake(early),
            Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) if !expired => {
                // The end of the job wakes the archive.
                if !early {
                    archive.next_at_ms = archive.look_at(now);
                    write_archive(core, archive)?;
                }
                return Ok(false);
            }
            _ => archive.stage = ArchiveStage::Abandoning,
        }
        archive.record.recopying = false;
        archive.next_at_ms = now;
        write_archive(core, archive)?;
        Ok(archive.stage == ArchiveStage::Committing)
    }

    /// Acts on a decoded answer of a commit or an abandon.
    fn settle_answer(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        mut archive: Archive,
        answer: ArchiveAnswer,
        report: &mut ArchiveReport,
    ) -> Result<()> {
        let core = &self.core;
        let operation = archive.record.operation_id;
        let waited = std::mem::take(&mut archive.record.backoff_ms);
        match answer {
            ArchiveAnswer::Committed => {
                self.commit_archived(entry, &archive)?;
                report.committed += 1;
            }
            ArchiveAnswer::Superseded => {
                set_state(core, entry, &operation, NodeState::Paused)?;
                delete_archive(core, &archive)?;
                report.ended += 1;
            }
            ArchiveAnswer::Deleted => {
                end_run(
                    core,
                    entry,
                    &OperationId::new_create(),
                    None,
                    Some("deleted"),
                    false,
                )?;
                self.cancel_archive_publication(&archive);
                delete_archive(core, &archive)?;
                report.ended += 1;
            }
            ArchiveAnswer::Abandoned => {
                self.attempt_failed(entry, archive, "publication_failed", report)?;
            }
            ArchiveAnswer::StaleCopies(stale) if archive.stage == ArchiveStage::Committing => {
                self.await_new_copies(archive, &stale)?;
            }
            ArchiveAnswer::Expired | ArchiveAnswer::Refused | ArchiveAnswer::StaleCopies(_) => {
                if archive.stage == ArchiveStage::Abandoning {
                    // The abandon itself did not settle the attempt: it is sent again later.
                    archive.record.backoff_ms = waited;
                    backoff(core, &mut archive, core.now_ms());
                } else {
                    archive.stage = ArchiveStage::Abandoning;
                    archive.next_at_ms = core.now_ms();
                }
                write_archive(core, &archive)?;
            }
        }
        Ok(())
    }

    /// One step of a handoff's archive. Its calls are sent again every second, never backing
    /// off: the guest is stopped for every wait.
    fn step_handoff(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        mut archive: Archive,
        early: bool,
        report: &mut ArchiveReport,
    ) -> Result<Stepped> {
        let core = &self.core;
        let now = core.now_ms();
        let Some(handoff) = archive.record.handoff.clone() else {
            return Ok(Stepped::Went);
        };
        tracing::debug!(
            sandbox = %archive.sandbox,
            stage = archive.stage.as_str(),
            phase = ?self.publication_status(archive.artifact).ok().flatten().map(|s| s.phase),
            "a handoff's step"
        );
        match archive.stage {
            ArchiveStage::Due => {
                let operation = OperationId::new_create();
                archive.record.publication = Some(operation);
                let stopped = if handoff.stopped_at_ms > 0 {
                    handoff.stopped_at_ms
                } else {
                    now
                };
                let bound = if handoff.stop_timeout_secs > 0 {
                    i64::try_from(handoff.stop_timeout_secs.saturating_mul(1_000))
                        .unwrap_or(i64::MAX)
                } else {
                    i64::try_from(core.settings.publication_deadline.as_millis())
                        .unwrap_or(i64::MAX)
                };
                archive.record.commit_not_after_ms = stopped.saturating_add(bound);
                archive.stage = ArchiveStage::Publishing;
                archive.next_at_ms = archive.look_at(now);
                if let Some(lasts) = core.mobility.stopped_for(&archive.sandbox) {
                    observe(HandoffPhase::Seal, lasts);
                }
                if let Err(error) = self.start_publication(&archive, operation) {
                    // The guest is stopped for every wait: a closure the node cannot lay out for
                    // the target now moves nowhere, and the guest runs on here at once.
                    tracing::warn!(sandbox = %archive.sandbox, artifact = %archive.artifact, %error, "a handoff's publication did not start: it rolls back");
                    return self.handoff_failed(entry, &archive, "source_failed", report);
                }
                write_archive(core, &archive)?;
                report.started += 1;
                Ok(Stepped::Went)
            }
            ArchiveStage::Publishing => {
                if now > archive.record.commit_not_after_ms {
                    return self.handoff_failed(entry, &archive, "stop_timeout", report);
                }
                match self.publication_status(archive.artifact)?.map(|s| s.phase) {
                    Some(JobPhase::Published) => {
                        missed_wake(early);
                        set_state(
                            core,
                            entry,
                            &archive.record.operation_id,
                            NodeState::Archiving,
                        )?;
                        archive.stage = ArchiveStage::Committing;
                        archive.next_at_ms = now;
                        write_archive(core, &archive)?;
                        Ok(Stepped::Went)
                    }
                    Some(JobPhase::Failed | JobPhase::Cancelled | JobPhase::Ready) | None => {
                        self.handoff_failed(entry, &archive, "source_failed", report)
                    }
                    Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) => {
                        if !early {
                            archive.next_at_ms = archive.look_at(now);
                            write_archive(core, &archive)?;
                        }
                        Ok(Stepped::Went)
                    }
                }
            }
            ArchiveStage::Committing => {
                if !self.copies_stored(&mut archive, early)? {
                    return Ok(Stepped::Went);
                }
                Ok(self.asks(archive, Ask::Handoff, now))
            }
            ArchiveStage::Abandoning => Ok(self.asks(archive, Ask::Abandon, now)),
        }
    }

    /// Acts on the answer to a handoff's commit or abandon, asked at `now`.
    fn settle_handoff(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        mut archive: Archive,
        ask: Ask,
        now: i64,
        answered: std::result::Result<ArchiveAnswer, BoxError>,
        report: &mut ArchiveReport,
    ) -> Result<Stepped> {
        let core = &self.core;
        match (ask, answered) {
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::Committed)) => {
                self.commit_handoff(entry, &archive)?;
                report.committed += 1;
                Ok(Stepped::Went)
            }
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::Refused | ArchiveAnswer::Expired)) => {
                // Never run again on a refusal alone: the store's word settles it.
                archive.stage = ArchiveStage::Abandoning;
                archive.next_at_ms = now;
                write_archive(core, &archive)?;
                Ok(Stepped::Went)
            }
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::StaleCopies(stale))) => {
                self.await_new_copies(archive, &stale)?;
                Ok(Stepped::Went)
            }
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::Superseded)) => {
                self.handoff_failed(entry, &archive, "aborted", report)
            }
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::Abandoned)) => {
                self.handoff_failed(entry, &archive, "target_failed", report)
            }
            (Ask::Handoff | Ask::Commit, Ok(ArchiveAnswer::Deleted)) => {
                self.handoff_deleted(entry, &archive, report)?;
                Ok(Stepped::Went)
            }
            (Ask::Handoff | Ask::Commit, Err(error)) => {
                tracing::info!(sandbox = %archive.sandbox, %error, "a handoff's commit is sent again");
                // The call may have lasted until the attempt's deadline.
                if core.now_ms() > archive.record.commit_not_after_ms {
                    archive.stage = ArchiveStage::Abandoning;
                }
                archive.next_at_ms = now.saturating_add(1_000);
                write_archive(core, &archive)?;
                report.retried += 1;
                Ok(Stepped::Went)
            }
            (Ask::Abandon, Ok(ArchiveAnswer::Committed)) => {
                self.commit_handoff(entry, &archive)?;
                report.committed += 1;
                Ok(Stepped::Went)
            }
            (Ask::Abandon, Ok(ArchiveAnswer::Deleted)) => {
                self.handoff_deleted(entry, &archive, report)?;
                Ok(Stepped::Went)
            }
            (Ask::Abandon, Ok(_)) => self.handoff_failed(entry, &archive, "target_failed", report),
            (Ask::Abandon, Err(error)) => {
                tracing::info!(sandbox = %archive.sandbox, %error, "a handoff's abandon is sent again");
                archive.next_at_ms = now.saturating_add(1_000);
                write_archive(core, &archive)?;
                report.retried += 1;
                Ok(Stepped::Went)
            }
        }
    }

    /// Starts the publication of an archive's checkpoint as `operation`: a fresh attempt where
    /// the last one ended, and nothing where one stands. Refuses for good a checkpoint that the
    /// node cannot publish.
    fn start_publication(&self, archive: &Archive, operation: OperationId) -> Result<()> {
        match self.publication_status(archive.artifact)? {
            Some(status) if status.phase.is_ended() => {
                if self.restart_publication(archive.artifact, operation)? {
                    return Ok(());
                }
            }
            Some(_) => return Ok(()),
            None => {}
        }
        let status = self.ensure_publication(order(archive, operation))?;
        if status.phase == JobPhase::Failed {
            return Err(EngineError::Unsupported {
                what: format!(
                    "a publication of {}: {}",
                    archive.artifact,
                    status.reason.unwrap_or_default()
                ),
                location: snafu::location!(),
            });
        }
        Ok(())
    }

    /// The handoff committed on the source: the held VM ends, and the row ends with its
    /// checkpoint kept as a copy until its release.
    fn commit_handoff(&self, entry: &SandboxEntry, archive: &Archive) -> Result<()> {
        kp::kp_hc(&archive.record.operation_id);
        self.end_held(&archive.sandbox, archive.record.operation_id);
        self.commit_archived(entry, archive)
    }

    /// The store says the sandbox is deleted: the held VM and the run end.
    fn handoff_deleted(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        archive: &Archive,
        report: &mut ArchiveReport,
    ) -> Result<()> {
        self.end_held(&archive.sandbox, archive.record.operation_id);
        end_run(
            &self.core,
            entry,
            &OperationId::new_create(),
            None,
            Some("deleted"),
            false,
        )?;
        self.cancel_archive_publication(archive);
        delete_archive(&self.core, archive)?;
        report.ended += 1;
        Ok(())
    }

    /// A handoff that did not commit rolls back: its publication is cancelled and its export
    /// reclaimed, the row is paused again and the archive row goes, then the held VM runs again
    /// (or the checkpoint restore is owed), and the migration is told where the sandbox is.
    fn handoff_failed(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        archive: &Archive,
        reason: &'static str,
        report: &mut ArchiveReport,
    ) -> Result<Stepped> {
        let core = &self.core;
        let Some(handoff) = archive.record.handoff.clone() else {
            return Ok(Stepped::Went);
        };
        let attempt = archive.attempt(self);
        self.cancel_archive_publication(archive);
        // What the export laid out for the target is no one's now.
        if let Err(error) = crate::entry::publish::reclaim_export(core, archive.artifact) {
            tracing::info!(artifact = %archive.artifact, %error, "a rolled-back handoff's export waits for the sweep");
        }
        set_state(core, entry, &archive.record.operation_id, NodeState::Paused)?;
        // The migration hears of it even where this process ends before the rollback does.
        let migration = OperationId::from_uuid(handoff.migration);
        let owed = failures::of_rollback(migration, archive.sandbox, reason, core.now_ms())?;
        end_archive(core, archive, Some(owed))?;
        report.ended += 1;
        kp::kp_hr(&archive.record.operation_id);
        let entry = core
            .row_any(&archive.sandbox)?
            .unwrap_or_else(|| entry.clone());
        let (owed, failure) = self.roll_back(&entry, &handoff, reason)?;
        match owed {
            Owed::Nothing => {
                self.tell_handoff(&attempt, failure);
                Ok(Stepped::Went)
            }
            Owed::Restore { reason } => Ok(Stepped::Owed(Box::new(attempt), reason)),
        }
    }

    /// An attempt that cannot commit: an operation's archive ends and the operation is told
    /// why; the node's own arms a fresh attempt, so the checkpoint never stays on the node.
    fn attempt_failed(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
        mut archive: Archive,
        reason: &str,
        report: &mut ArchiveReport,
    ) -> Result<()> {
        let core = &self.core;
        let operation = archive.record.operation_id;
        set_state(core, entry, &operation, NodeState::Paused)?;
        self.cancel_archive_publication(&archive);
        match archive.record.owner {
            // A handoff's failures are its own (its rollback); one met here ends the archive.
            ArchiveOwner::Operation | ArchiveOwner::Handoff => {
                let failure = archive.failure(reason, core.now_ms())?;
                end_archive(core, &archive, failure)?;
                report.ended += 1;
            }
            ArchiveOwner::Node => {
                archive.record.publication = None;
                archive.stage = ArchiveStage::Due;
                archive.attempt = archive.attempt.saturating_add(1);
                archive.record.commit_not_after_ms = 0;
                // The wait doubles over attempts that fail in a row: each encodes the closure.
                backoff(core, &mut archive, core.now_ms());
                write_archive(core, &archive)?;
            }
        }
        Ok(())
    }

    /// The archive committed: the row ends archived, and its checkpoint stays as a kept copy.
    fn commit_archived(&self, entry: &SandboxEntry, archive: &Archive) -> Result<()> {
        let core = &self.core;
        let now = core.now_ms();
        let draft = ended_draft(entry, Some("archived"), false, now)?;
        core.commit(
            &archive.record.operation_id,
            WriterUse::Step,
            entry.sandbox_id,
            Some(draft),
            &[],
            None,
        )?;
        // The sandbox ends here: its mounts' rows go, and its live mount count is given back.
        if let Err(error) = core.mounts.release(entry.sandbox_id) {
            tracing::warn!(sandbox = %entry.sandbox_id, %error, "an archived sandbox's mounts were not released");
        }
        self.keep_copy(archive)?;
        delete_archive(core, archive)?;
        if let Err(error) = self.publication_readied(archive.artifact) {
            tracing::debug!(artifact = %archive.artifact, %error, "an archive's publication was not ended");
        }
        Ok(())
    }

    fn keep_copy(&self, archive: &Archive) -> Result<()> {
        let core = &self.core;
        let now = core.now_ms();
        // Its target reads it, and so does each next one until the sandbox runs.
        let read_by_others = archive.record.handoff.is_some();
        let row = KeptCopyRow {
            artifact_id: archive.artifact,
            kept_at_ms: now,
            ask_at_ms: read_by_others.then(|| now.saturating_add(self.kept_copy_age_ms())),
            body: BodyCodec::json(
                "kept_copies",
                &serde_json::json!({ "sandbox_id": archive.sandbox.to_string() }),
            )
            .context(StoreSnafu)?,
        };
        let held = core
            .store
            .node()
            .read(|view| view.artifact(&archive.artifact))
            .context(StoreSnafu)?
            .is_some();
        if !held {
            return Ok(());
        }
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.put_kept_copy(&row))
            .context(StoreSnafu)
    }

    fn cancel_archive_publication(&self, archive: &Archive) {
        if let Err(error) = self.cancel_publication(archive.artifact) {
            tracing::debug!(artifact = %archive.artifact, %error, "an archive's publication was not cancelled");
        }
    }

    /// A local resume settles the paused sandbox's archive first, on the node: a `due` archive
    /// is cleared, a `publishing` one cleared and its publication stopped (its operation told it
    /// was overtaken), and a `committing` or `abandoning` one settled by an abandon: `committed`
    /// archives the sandbox, which the resume refuses (the archived path resumes it); `abandoned`
    /// lets the resume go on. No answer refuses the resume, retryably.
    pub(crate) fn settle_archive_for_resume(
        &self,
        entry: &std::sync::Arc<SandboxEntry>,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(archive) = read_archive(core, &sandbox)? else {
            if entry.state == NodeState::Archiving {
                set_state(core, entry, &OperationId::new_create(), NodeState::Paused)?;
            }
            return Ok(());
        };
        if archive.record.handoff.is_some() {
            // Until the commit is decided, only the handoff's own rollback runs the guest.
            return Err(EngineError::ArchiveSettling {
                sandbox,
                reason: "a handoff of the sandbox is undecided".to_owned(),
                location: snafu::location!(),
            });
        }
        match archive.stage {
            ArchiveStage::Due | ArchiveStage::Publishing => {
                if archive.stage == ArchiveStage::Publishing {
                    self.cancel_archive_publication(&archive);
                }
                let failure = archive.failure("resumed", core.now_ms())?;
                end_archive(core, &archive, failure)
            }
            ArchiveStage::Committing | ArchiveStage::Abandoning => {
                let answered = if core.archives.available() {
                    core.archives.abandon(&archive.attempt(self))
                } else {
                    Err(agentrun_error::BoxError::new(EngineError::invalid(
                        "the node has no archive authority",
                    )))
                };
                match answered {
                    Ok(ArchiveAnswer::Committed) => {
                        self.commit_archived(entry, &archive)?;
                        Err(EngineError::Archived {
                            sandbox,
                            location: snafu::location!(),
                        })
                    }
                    Ok(answer @ (ArchiveAnswer::Abandoned | ArchiveAnswer::Superseded)) => {
                        set_state(core, entry, &archive.record.operation_id, NodeState::Paused)?;
                        self.cancel_archive_publication(&archive);
                        // An abandon ends the attempt and not the operation.
                        let failure = match answer {
                            ArchiveAnswer::Abandoned => {
                                archive.failure("resumed", core.now_ms())?
                            }
                            _ => None,
                        };
                        end_archive(core, &archive, failure)
                    }
                    Ok(ArchiveAnswer::Deleted) => {
                        end_run(
                            core,
                            entry,
                            &OperationId::new_create(),
                            None,
                            Some("deleted"),
                            false,
                        )?;
                        delete_archive(core, &archive)?;
                        Err(EngineError::NotFound {
                            sandbox,
                            location: snafu::location!(),
                        })
                    }
                    Ok(
                        ArchiveAnswer::Expired
                        | ArchiveAnswer::Refused
                        | ArchiveAnswer::StaleCopies(_),
                    ) => Err(EngineError::ArchiveSettling {
                        sandbox,
                        reason: "the attempt expired and its abandon is owed".to_owned(),
                        location: snafu::location!(),
                    }),
                    Err(error) => Err(EngineError::ArchiveSettling {
                        sandbox,
                        reason: error.to_string(),
                        location: snafu::location!(),
                    }),
                }
            }
        }
    }

    fn kept_copy_age_ms(&self) -> i64 {
        i64::try_from(self.core.settings.kept_copy_max_age.as_millis()).unwrap_or(i64::MAX)
    }

    /// Asks the cell about the kept copies that other nodes were told to read, and removes each
    /// that nobody needs any more: answers how many. The cell's notice ends such a copy as soon as
    /// the sandbox runs; the question is for a notice that is owed no more, or never was. While
    /// the cell does not answer, every such copy stays: it may be the only one there is.
    pub(crate) fn remove_unneeded_copies(&self) -> usize {
        let core = &self.core;
        let now = core.now_ms();
        let read = core
            .store
            .node()
            .read(|view| Ok((view.kept_for_others()?, view.kept_copies_to_ask(now, PASS)?)));
        let (held, due) = match read {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(%error, "the kept copies of moved sandboxes do not read");
                return 0;
            }
        };
        METRICS
            .handoff_exports_held
            .set(i64::try_from(held).unwrap_or(i64::MAX));
        let mut removed = 0;
        for copy in due {
            let Some(sandbox) = kept_copy_sandbox(&copy) else {
                continue;
            };
            match core.archives.copy_needed(sandbox, copy.artifact_id) {
                Ok(false) if self.remove_kept_copy(&copy) => {
                    removed += 1;
                    continue;
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::info!(%sandbox, artifact = %copy.artifact_id, %error,
                        "the control plane does not say whether a kept copy is needed");
                    break;
                }
            }
            let later = KeptCopyRow {
                ask_at_ms: Some(now.saturating_add(ASK_AGAIN_MS)),
                ..copy
            };
            if let Err(error) = core
                .store
                .node()
                .write(WriterUse::StepRecords, |txn| txn.put_kept_copy(&later))
            {
                tracing::warn!(artifact = %later.artifact_id, %error, "a kept copy's next question was not recorded");
            }
        }
        removed
    }

    /// Removes the kept copies past their age: their checkpoints and records. Answers how many.
    /// One that other nodes were told to read has no age.
    pub(crate) fn remove_kept_copies(&self) -> usize {
        let core = &self.core;
        let cutoff = core.now_ms().saturating_sub(self.kept_copy_age_ms());
        let kept = match core
            .store
            .node()
            .read(|view| view.kept_copies_before(cutoff, PASS))
        {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%error, "the kept copies do not read");
                return 0;
            }
        };
        kept.into_iter()
            .filter(|copy| self.remove_kept_copy(copy))
            .count()
    }

    /// Removes the kept copy `copy`: its record, then its checkpoint's files. A copy is passed
    /// over while its sandbox has an attempt in flight or its lock is taken (an unarchive may
    /// restore from it), or while a live row stands on it or started from it. Answers whether
    /// it went, files and all; files a failure leaves belong to no record, and the sweep of
    /// unclaimed checkpoints takes them.
    pub(crate) fn remove_kept_copy(&self, copy: &KeptCopyRow) -> bool {
        let core = &self.core;
        let artifact = copy.artifact_id;
        let sandbox = kept_copy_sandbox(copy);
        if sandbox.is_some_and(|sandbox| core.attempts.running(&sandbox)) {
            return false;
        }
        let _lock = match sandbox {
            Some(sandbox) => match core.locks.try_acquire(sandbox) {
                Some(lock) => Some(lock),
                None => return false,
            },
            None => None,
        };
        let named = core.store.live_rows().iter().any(|entry| {
            entry.record.checkpoint() == Some(&artifact)
                || entry.record.start.checkpoint.as_ref() == Some(&artifact)
        });
        if named {
            return false;
        }
        let directory = crate::entry::create::load_checkpoint(core, &artifact)
            .ok()
            .map(|record| std::path::PathBuf::from(record.directory));
        if let Err(error) = core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.delete_artifact(&artifact))
        {
            tracing::warn!(%artifact, %error, "a kept copy's record was not removed");
            return false;
        }
        if let Some(directory) = &directory
            && let Err(error) =
                crate::entry::capture::remove_checkpoint(core, OperationId::new_create(), directory)
        {
            tracing::warn!(%artifact, %error,
                "a kept copy's files were not removed; the sweep of unclaimed checkpoints takes them");
            return false;
        }
        true
    }
}

#[cfg(test)]
#[path = "archive.test.rs"]
mod tests;
