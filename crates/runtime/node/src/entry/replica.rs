//! Replica rounds on the owner node: periodic protection of a running sandbox whose start named
//! a replica period.
//!
//! The node database's `replicas` table holds one row per protected run (its tenancy), written
//! when the node first sees the run, with its first round one period later; the loop that steps
//! the rows is [`crate::entry::replica_tasks`]. At each period it reads the CPU time of the VMM: a guest that used less than `busy_cpu_permille`
//! thousandths of one CPU since its last capture costs no round, and the use adds up over
//! skipped periods. A busy guest takes a round: an online snapshot with no hook under the round's
//! operation, named by the recovery checkpoint the store derives the same way; its publication;
//! then `replicas:commit`, sent again after a backoff until it has a decoded answer.
//!
//! - `committed`: the round's checkpoint is held, the one before dropped;
//! - `stale` or `pending`: the round's checkpoint is dropped and the rounds go on;
//! - `superseded` or `deleted`: the rounds of this tenancy stop.
//!
//! When the run ends on the node (its row ended or gone, or at another tenancy), a commit that
//! was sent and has no decoded answer is sent again until it has one, and only then the release
//! (`replicas:release`) is sent until answered; a round whose commit was never sent is dropped
//! with its publication. A paused guest lets its held checkpoint go; the anchor keeps the
//! replica. A failed snapshot or publication keeps the last replica and the sandbox runs on.

use std::sync::Arc;

use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest};
use agentrun_node_store::{BodyCodec, NodeState, ReplicaRow, SandboxEntry, WriterUse};
use agentrun_publication::{EncodeOrder, StepClass};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::Engine;
use crate::entry::publish::{JobPhase, PublicationKind, PublicationOrder};
use crate::entry::{Mutation, SnapshotRequest};
use crate::error::{Result, StoreSnafu};
use crate::kp;
use crate::metrics::{METRICS, ReplicaOutcome};
use crate::subsystems::{ReplicaAnswer, ReplicaRound};

/// The table a replica's record is encoded for.
pub(crate) const TABLE: &str = "replicas";

/// How long a round waits for the end of its publication, which wakes it, before it looks for
/// itself, in milliseconds.
const LOOK_MS: i64 = 60_000;

/// The steps a replica takes in one turn: its publication's end, its commit and the release after
/// it, each after the last with no pause.
const STEPS: usize = 4;

/// The first wait of a commit or release a transport error failed, in milliseconds.
const RETRY_FIRST_MS: u64 = 1_000;

/// The longest wait between two sends, in milliseconds.
const RETRY_MAX_MS: u64 = 60_000;

/// Where a replica's round stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplicaStage {
    /// No round in flight.
    #[default]
    Idle,
    /// The round's checkpoint is published.
    Publishing,
    /// `replicas:commit` may have been sent.
    Committing,
    /// The run ended: the release is owed.
    Releasing,
    /// The anchor moved on (`superseded`, `deleted`): no round of this tenancy is taken again.
    Stopped,
}

/// A replica's record beside its row's columns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReplicaRecord {
    stage: ReplicaStage,
    /// The period, in seconds.
    period_secs: u64,
    /// The VMM's CPU time at the last capture, in microseconds.
    #[serde(default)]
    cpu_mark_usec: Option<u64>,
    /// The round in flight.
    #[serde(default)]
    flight_round: u64,
    /// The publication's operation of the round in flight.
    #[serde(default)]
    publication: Option<OperationId>,
    /// The wait of the next call a transport error failed.
    #[serde(default)]
    backoff_ms: u64,
    /// The run ended after a commit was sent: the commit is settled before the release.
    #[serde(default)]
    ended: bool,
}

/// What one pass of the replicas did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplicaReport {
    /// Runs the loop began to protect.
    pub begun: usize,
    /// Rounds captured.
    pub captured: usize,
    /// Rounds committed.
    pub committed: usize,
    /// Rounds a quiet guest skipped.
    pub skipped: usize,
    /// Replicas released or let go.
    pub released: usize,
    /// Calls sent again.
    pub retried: usize,
}

fn record_of(row: &ReplicaRow) -> Result<ReplicaRecord> {
    row.body.decode(TABLE).context(StoreSnafu)
}

/// Whether the control store may hold a replica of the run that `row` protects.
pub(crate) fn may_have_committed(row: &ReplicaRow) -> bool {
    row.committed_at_ms.is_some()
        || record_of(row).map_or(true, |record| record.stage == ReplicaStage::Committing)
}

impl ReplicaRecord {
    /// The record of a run whose rounds begin.
    pub(crate) fn of_period(period_secs: u64) -> Self {
        ReplicaRecord {
            period_secs,
            ..ReplicaRecord::default()
        }
    }

    pub(crate) fn period_ms(&self) -> i64 {
        i64::try_from(self.period_secs.saturating_mul(1_000)).unwrap_or(i64::MAX)
    }
}

/// What a look at a replica's row found it owes.
#[derive(Debug)]
pub(crate) enum Looked {
    /// Nothing, and its next look stands.
    Rests,
    /// Nothing but its next look, which the row carries.
    Next(ReplicaRow),
    /// The guest was busy: a round is due.
    Round {
        /// The guest's period.
        period_ms: i64,
    },
    /// A commit, a release, what the end of its publication leads to, or the end of its rounds.
    Call,
}

fn backoff(record: &mut ReplicaRecord) -> u64 {
    record.backoff_ms = if record.backoff_ms == 0 {
        RETRY_FIRST_MS
    } else {
        record.backoff_ms.saturating_mul(2).min(RETRY_MAX_MS)
    };
    record.backoff_ms
}

impl<D: Driver + 'static> Engine<D> {
    /// What `row` owes: a look costs a read of a counter, and writes nothing here.
    pub(crate) fn look_at_replica(
        &self,
        row: &ReplicaRow,
        report: &mut ReplicaReport,
    ) -> Result<Looked> {
        let now = self.core.now_ms();
        let record = record_of(row)?;
        let due = row.next_at_ms <= now;
        let next_at = |wait: i64| {
            let mut next = row.clone();
            next.next_at_ms = now.saturating_add(wait);
            Looked::Next(next)
        };
        let Some(entry) = self.protected_run(row)? else {
            // The run ended. A call that failed waits its time out first.
            return Ok(if due || record.backoff_ms == 0 {
                Looked::Call
            } else {
                Looked::Rests
            });
        };
        Ok(match record.stage {
            ReplicaStage::Publishing => {
                let phase = match row.flight_artifact {
                    Some(artifact) => self.publication_status(artifact)?.map(|s| s.phase),
                    None => None,
                };
                match phase {
                    Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) if due => {
                        next_at(LOOK_MS)
                    }
                    Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) => {
                        Looked::Rests
                    }
                    _ => Looked::Call,
                }
            }
            _ if !due => Looked::Rests,
            ReplicaStage::Stopped => next_at(record.period_ms()),
            ReplicaStage::Committing | ReplicaStage::Releasing => Looked::Call,
            ReplicaStage::Idle if entry.state != NodeState::Running => {
                self.core.replica_tasks.caught_up(&row.sandbox_id);
                if row.held_artifact.is_some() {
                    Looked::Call
                } else {
                    next_at(record.period_ms())
                }
            }
            ReplicaStage::Idle if self.busy(&entry, &record) => Looked::Round {
                period_ms: record.period_ms(),
            },
            ReplicaStage::Idle => {
                self.core.replica_tasks.caught_up(&row.sandbox_id);
                report.skipped += 1;
                count_round(ReplicaOutcome::Idle);
                next_at(record.period_ms())
            }
        })
    }

    /// The live run `row` protects: none where it ended, or runs at another tenancy.
    fn protected_run(&self, row: &ReplicaRow) -> Result<Option<Arc<SandboxEntry>>> {
        Ok(self.core.row_any(&row.sandbox_id)?.filter(|entry| {
            entry.record.tenancy.0 == row.tenancy
                && !matches!(entry.state, NodeState::Ended | NodeState::Quarantined)
        }))
    }

    fn replica_row(&self, sandbox: &SandboxId) -> Result<Option<ReplicaRow>> {
        self.core
            .store
            .node()
            .read(|view| view.replica(sandbox))
            .context(StoreSnafu)
    }

    /// Takes the calls of `sandbox`'s replica as far as they go without waiting.
    pub(crate) fn drive_replica(
        &self,
        sandbox: &SandboxId,
        report: &mut ReplicaReport,
    ) -> Result<()> {
        for _ in 0..STEPS {
            let Some(row) = self.replica_row(sandbox)? else {
                return Ok(());
            };
            let stage = record_of(&row)?.stage;
            if !matches!(self.look_at_replica(&row, report)?, Looked::Call) {
                return Ok(());
            }
            self.call_replica(&row, report)?;
            let after = self.replica_row(sandbox)?;
            if after
                .map(|row| record_of(&row))
                .transpose()?
                .map(|r| r.stage)
                == Some(stage)
            {
                return Ok(());
            }
        }
        self.core.replica_tasks.tasks.wake.notify(*sandbox);
        Ok(())
    }

    /// Captures the due round of `sandbox` and orders its publication.
    pub(crate) fn take_round(&self, sandbox: &SandboxId, report: &mut ReplicaReport) -> Result<()> {
        let core = &self.core;
        let Some(mut row) = self.replica_row(sandbox)? else {
            return Ok(());
        };
        let mut record = record_of(&row)?;
        let running = self
            .protected_run(&row)?
            .is_some_and(|entry| entry.state == NodeState::Running);
        if record.stage != ReplicaStage::Idle || !running {
            // What it owes now is the next look's to say.
            core.replica_tasks.tasks.wake.notify(*sandbox);
            return Ok(());
        }
        // A round that was begun is finished under its own number. One that failed is not taken
        // again: its operation would answer as it did, and the run would never be replicated.
        let round = match row.flight_artifact {
            Some(_) if record.flight_round > row.round => record.flight_round,
            _ => row.round.max(record.flight_round).saturating_add(1),
        };
        let operation = OperationId::replica_round(row.sandbox_id, row.tenancy, round);
        let artifact = ArtifactId::archive(row.sandbox_id, row.tenancy, operation);
        // The round is counted in the row before its capture.
        record.flight_round = round;
        row.flight_artifact = Some(artifact);
        self.write_replica(&row, &record)?;
        let mutation = Mutation {
            operation_id: operation,
            digest: SemanticDigest::of_bytes(operation.to_string().as_bytes()),
            run: None,
        };
        let captured = self.snapshot_inner(row.sandbox_id, mutation, artifact);
        let now = core.now_ms();
        if let Err(error) = captured {
            tracing::info!(%sandbox, %error, "a replica round's capture failed; the last replica stays");
            count_round(ReplicaOutcome::Failed);
            row.flight_artifact = None;
            row.next_at_ms = now.saturating_add(record.period_ms());
            return self.write_replica(&row, &record);
        }
        record.cpu_mark_usec = self.cpu_usec(&row.sandbox_id);
        report.captured += 1;
        count_round(ReplicaOutcome::Captured);
        let publication = OperationId::new_create();
        record.publication = Some(publication);
        record.stage = ReplicaStage::Publishing;
        self.ensure_publication(PublicationOrder {
            artifact_id: artifact,
            operation_id: publication,
            kind: PublicationKind::Replica,
            encode: EncodeOrder {
                artifact_id: artifact,
                operation_id: publication,
                artifact: None,
                memory: None,
                disk: None,
                written_drives: Vec::new(),
                tools: None,
                class: StepClass::Background,
            },
        })?;
        core.replica_tasks.captured(*sandbox, artifact);
        // The publication's end wakes the round.
        row.next_at_ms = now.saturating_add(LOOK_MS);
        self.write_replica(&row, &record)
    }

    fn write_replica(&self, row: &ReplicaRow, record: &ReplicaRecord) -> Result<()> {
        let core = &self.core;
        let mut row = row.clone();
        row.body = BodyCodec::json(TABLE, record).context(StoreSnafu)?;
        core.check_alive()?;
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.put_replica(&row))
            .context(StoreSnafu)
    }

    /// One step of what a look found `row` owes beside a round.
    fn call_replica(&self, row: &ReplicaRow, report: &mut ReplicaReport) -> Result<()> {
        let now = self.core.now_ms();
        let mut row = row.clone();
        let mut record = record_of(&row)?;
        if self.protected_run(&row)?.is_none() {
            if record.stage == ReplicaStage::Stopped {
                return self.stop_replica(row, None);
            }
            return self.end_replica(row, record, report);
        }
        match record.stage {
            ReplicaStage::Stopped => Ok(()),
            ReplicaStage::Releasing => self.end_replica(row, record, report),
            ReplicaStage::Idle => {
                // A paused guest lets its held checkpoint go; the anchor keeps the replica.
                if let Some(held) = row.held_artifact.take() {
                    self.drop_replica_checkpoint(held);
                }
                row.next_at_ms = now.saturating_add(record.period_ms());
                self.write_replica(&row, &record)
            }
            ReplicaStage::Publishing => {
                let Some(artifact) = row.flight_artifact else {
                    record.stage = ReplicaStage::Idle;
                    row.next_at_ms = now.saturating_add(record.period_ms());
                    return self.write_replica(&row, &record);
                };
                match self
                    .publication_status(artifact)?
                    .map(|status| status.phase)
                {
                    Some(JobPhase::Published | JobPhase::Ready) => {
                        record.stage = ReplicaStage::Committing;
                        record.backoff_ms = 0;
                        row.next_at_ms = now;
                        self.write_replica(&row, &record)
                    }
                    Some(JobPhase::Failed | JobPhase::Cancelled) | None => {
                        tracing::info!(sandbox = %row.sandbox_id, "a replica round's publication failed; the last replica stays");
                        count_round(ReplicaOutcome::Failed);
                        self.drop_replica_checkpoint(artifact);
                        row.flight_artifact = None;
                        record.stage = ReplicaStage::Idle;
                        row.next_at_ms = now.saturating_add(record.period_ms());
                        self.write_replica(&row, &record)
                    }
                    Some(JobPhase::Encoding | JobPhase::Sending | JobPhase::Blocked) => Ok(()),
                }
            }
            ReplicaStage::Committing => {
                let answered = self.commit_round(&row, &record);
                match answered {
                    Some(answer) => {
                        self.settle_round(&mut row, &mut record, answer, report)?;
                        if matches!(answer, ReplicaAnswer::Superseded | ReplicaAnswer::Deleted) {
                            return self.stop_replica(row, Some(record));
                        }
                        self.write_replica(&row, &record)
                    }
                    None => {
                        report.retried += 1;
                        row.next_at_ms =
                            now.saturating_add(i64::try_from(backoff(&mut record)).unwrap_or(0));
                        self.write_replica(&row, &record)
                    }
                }
            }
        }
    }

    /// The online capture of a round: no hook runs.
    fn snapshot_inner(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        artifact: ArtifactId,
    ) -> Result<()> {
        crate::entry::trim::trim_before_capture(&self.core, sandbox, mutation.operation_id);
        self.snapshot_as(
            sandbox,
            SnapshotRequest {
                mutation,
                hook_timeout_ms: None,
            },
            Some(artifact),
            false,
            agentrun_mounts::CaptureKind::ReplicaRound,
            None,
        )
        .map(|_| ())
    }

    /// Sends the commit of the round in flight; `None` where no decoded answer came.
    fn commit_round(&self, row: &ReplicaRow, record: &ReplicaRecord) -> Option<ReplicaAnswer> {
        let core = &self.core;
        let artifact = row.flight_artifact?;
        let status = self.publication_status(artifact).ok().flatten();
        let round = ReplicaRound {
            sandbox: row.sandbox_id,
            tenancy: row.tenancy,
            round: record.flight_round,
            artifact,
            operation: OperationId::replica_round(row.sandbox_id, row.tenancy, record.flight_round),
            location: status.as_ref().and_then(|status| status.location.clone()),
            copies: status
                .as_ref()
                .map(|status| status.copies.clone())
                .unwrap_or_default(),
            manifest_digest: status
                .as_ref()
                .and_then(|status| status.content.as_ref())
                .map(|content| content.manifest_digest),
        };
        let answered = core.archives.replica_commit(&round);
        kp::kp_rp1(&round.operation);
        match answered {
            Ok(answer) => Some(answer),
            Err(error) => {
                tracing::info!(sandbox = %row.sandbox_id, %error, "a replica commit is sent again");
                None
            }
        }
    }

    fn settle_round(
        &self,
        row: &mut ReplicaRow,
        record: &mut ReplicaRecord,
        answer: ReplicaAnswer,
        report: &mut ReplicaReport,
    ) -> Result<()> {
        let now = self.core.now_ms();
        let flight = row.flight_artifact.take();
        record.stage = ReplicaStage::Idle;
        record.backoff_ms = 0;
        row.next_at_ms = now.saturating_add(record.period_ms());
        count_round(outcome_of(answer));
        match answer {
            ReplicaAnswer::Committed => {
                report.committed += 1;
                self.core.replica_tasks.caught_up(&row.sandbox_id);
                if let Some(before) = row.held_artifact.take() {
                    self.drop_replica_checkpoint(before);
                }
                row.held_artifact = flight;
                row.round = record.flight_round;
                row.committed_at_ms = Some(now);
                let tasks = &self.core.replica_tasks;
                tasks.committed(row.sandbox_id, row.tenancy, now);
                if let Some(artifact) = flight
                    && let Err(error) = self.publication_readied(artifact)
                {
                    tracing::debug!(%artifact, %error, "a replica's publication was not ended");
                }
            }
            ReplicaAnswer::Stale | ReplicaAnswer::Pending => {
                if let Some(artifact) = flight {
                    self.drop_replica_checkpoint(artifact);
                }
                row.round = record.flight_round;
            }
            ReplicaAnswer::Superseded | ReplicaAnswer::Deleted => {
                if let Some(artifact) = flight {
                    self.drop_replica_checkpoint(artifact);
                }
            }
        }
        Ok(())
    }

    /// The run ended: a sent commit is settled first, then the release is sent until answered,
    /// then the row and its checkpoints go.
    fn end_replica(
        &self,
        mut row: ReplicaRow,
        mut record: ReplicaRecord,
        report: &mut ReplicaReport,
    ) -> Result<()> {
        let now = self.core.now_ms();
        match record.stage {
            ReplicaStage::Committing => {
                record.ended = true;
                match self.commit_round(&row, &record) {
                    Some(answer) => {
                        self.settle_round(&mut row, &mut record, answer, report)?;
                        record.stage = ReplicaStage::Releasing;
                        row.next_at_ms = now;
                    }
                    None => {
                        report.retried += 1;
                        row.next_at_ms =
                            now.saturating_add(i64::try_from(backoff(&mut record)).unwrap_or(0));
                    }
                }
                self.write_replica(&row, &record)
            }
            ReplicaStage::Idle | ReplicaStage::Publishing => {
                // A round whose commit was never sent is dropped with its publication.
                if let Some(artifact) = row.flight_artifact.take() {
                    let _ = self.cancel_publication(artifact);
                    self.drop_replica_checkpoint(artifact);
                }
                if row.committed_at_ms.is_none() {
                    return self.stop_replica(row, None);
                }
                record.stage = ReplicaStage::Releasing;
                record.backoff_ms = 0;
                row.next_at_ms = now;
                self.write_replica(&row, &record)
            }
            ReplicaStage::Stopped => self.stop_replica(row, None),
            ReplicaStage::Releasing => {
                kp::kp_rp2(&OperationId::replica_round(
                    row.sandbox_id,
                    row.tenancy,
                    row.round,
                ));
                match self
                    .core
                    .archives
                    .replica_release(row.sandbox_id, row.tenancy)
                {
                    Ok(_) => {
                        report.released += 1;
                        self.stop_replica(row, None)
                    }
                    Err(error) => {
                        tracing::info!(sandbox = %row.sandbox_id, %error, "a replica release is sent again");
                        report.retried += 1;
                        row.next_at_ms =
                            now.saturating_add(i64::try_from(backoff(&mut record)).unwrap_or(0));
                        self.write_replica(&row, &record)
                    }
                }
            }
        }
    }

    /// The rounds of the row's tenancy stop: its checkpoints go, and its row goes (`None`, the
    /// run ended) or stays `stopped` (the anchor moved on while the run lives) so no round of
    /// the tenancy is taken again.
    fn stop_replica(&self, mut row: ReplicaRow, live: Option<ReplicaRecord>) -> Result<()> {
        for artifact in [row.held_artifact.take(), row.flight_artifact.take()]
            .into_iter()
            .flatten()
        {
            self.drop_replica_checkpoint(artifact);
        }
        if let Some(mut record) = live {
            self.core.replica_tasks.caught_up(&row.sandbox_id);
            self.core.replica_tasks.let_go(&row.sandbox_id);
            record.stage = ReplicaStage::Stopped;
            row.next_at_ms = self.core.now_ms().saturating_add(record.period_ms());
            return self.write_replica(&row, &record);
        }
        self.core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.delete_replica(&row.sandbox_id)
            })
            .context(StoreSnafu)?;
        self.core.replica_tasks.forget(&row.sandbox_id);
        Ok(())
    }

    /// Drops a replica round's local checkpoint: its files and its record. The anchor keeps a
    /// committed replica in the origin.
    fn drop_replica_checkpoint(&self, artifact: ArtifactId) {
        let core = &self.core;
        let directory = crate::entry::create::load_checkpoint(core, &artifact)
            .ok()
            .map(|record| std::path::PathBuf::from(record.directory));
        if let Some(directory) = &directory
            && let Err(error) =
                crate::entry::capture::remove_checkpoint(core, OperationId::new_create(), directory)
        {
            tracing::debug!(%artifact, %error, "a replica's checkpoint files stay for the sweep");
        }
        if let Err(error) = core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.delete_artifact(&artifact))
        {
            tracing::debug!(%artifact, %error, "a replica's checkpoint record stays for the sweep");
        }
    }

    /// The VMM's CPU time, where the backend reads it.
    fn cpu_usec(&self, sandbox: &SandboxId) -> Option<u64> {
        self.vm_usage(sandbox)?.map(|usage| usage.cpu_usec)
    }

    /// Whether the guest used a period's budget of CPU since its last capture. A backend that
    /// reads no CPU time takes every round.
    fn busy(&self, entry: &SandboxEntry, record: &ReplicaRecord) -> bool {
        let Some(now) = self.cpu_usec(&entry.sandbox_id) else {
            return true;
        };
        let Some(mark) = record.cpu_mark_usec else {
            return true;
        };
        let budget = record
            .period_secs
            .saturating_mul(1_000_000)
            .saturating_mul(self.core.settings.replicas.busy_cpu_permille)
            / 1_000;
        // The mark stays where it was while the use adds up over skipped periods.
        now.saturating_sub(mark) >= budget
    }
}

/// Counts a round that ended as `outcome`.
fn count_round(outcome: ReplicaOutcome) {
    METRICS.replica_rounds_total.with(outcome).inc();
}

/// How a round the cell answered `answer` ended: committed, or refused.
pub(crate) fn outcome_of(answer: ReplicaAnswer) -> ReplicaOutcome {
    match answer {
        ReplicaAnswer::Committed => ReplicaOutcome::Committed,
        ReplicaAnswer::Stale
        | ReplicaAnswer::Pending
        | ReplicaAnswer::Superseded
        | ReplicaAnswer::Deleted => ReplicaOutcome::Refused,
    }
}

#[cfg(test)]
#[path = "replica.test.rs"]
mod tests;
