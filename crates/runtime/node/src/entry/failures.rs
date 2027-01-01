//! What an archive or a handoff that did not commit owes the control store: the word that no
//! commit comes, for which an operation waits there (an archived pause, or a migration).
//!
//! The word is a row of the node database from the write that ends the archive's own row, and it
//! goes once the cell has taken it: neither a cell that does not answer nor the end of this
//! process loses it. Told twice it changes nothing, since an operation that ended stays as it
//! ended.
//!
//! A handoff's word says where the sandbox is, too, which is known only once it is rolled back.
//! Its row stands before that and waits for it; where the process ended between the two, the
//! sandbox's own row answers instead.
//!
//! The archives' loop sends them, on one thread of its own and under no sandbox's lock.

use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::{BodyCodec, FailureReportRow, NodeState, WriterUse};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine, Threads};
use crate::entry::handoff::{HandoffFailure, HandoffOutcome};
use crate::error::{Result, StoreSnafu};
use crate::subsystems::FailedCommit;

/// The table a report's record is encoded for.
const TABLE: &str = "failure_reports";
/// The wait before a report is sent again that got no answer.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// The wait before the cell is asked again that answered and is not done with a report: until the
/// node is admitted, or the operation ends without it.
const NOT_YET: Duration = Duration::from_secs(60);
/// How long a rollback has to say where the sandbox is, before its row answers.
const ROLLBACK: Duration = Duration::from_secs(120);
/// The most reports one pass sends.
const TOLD_AT_ONCE: usize = 64;
/// How long the sender lets the store be that did not record what came of its pass.
const REST: Duration = Duration::from_secs(1);

/// A report as its row holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    sandbox_id: SandboxId,
    reason: String,
    of: Of,
}

/// What did not commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Of {
    Archive,
    /// A handoff, and where it left the sandbox; none before it is rolled back.
    Handoff(Option<HandoffOutcome>),
}

fn later(now_ms: i64, wait: Duration) -> i64 {
    now_ms.saturating_add(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX))
}

fn row(
    operation: OperationId,
    sandbox: SandboxId,
    reason: &str,
    of: Of,
    due_at_ms: i64,
) -> Result<FailureReportRow> {
    let report = Report {
        sandbox_id: sandbox,
        reason: reason.to_owned(),
        of,
    };
    Ok(FailureReportRow {
        operation_id: operation,
        due_at_ms,
        body: BodyCodec::json(TABLE, &report).context(StoreSnafu)?,
    })
}

/// The report of an operation's archive that ended for `reason`, due at once.
pub(crate) fn of_archive(
    operation: OperationId,
    sandbox: SandboxId,
    reason: &str,
    now_ms: i64,
) -> Result<FailureReportRow> {
    row(operation, sandbox, reason, Of::Archive, now_ms)
}

/// The report of a handoff that is to be rolled back for `reason`: due once the rollback had its
/// time to say where the sandbox is.
pub(crate) fn of_rollback(
    migration: OperationId,
    sandbox: SandboxId,
    reason: &str,
    now_ms: i64,
) -> Result<FailureReportRow> {
    let due = later(now_ms, ROLLBACK);
    row(migration, sandbox, reason, Of::Handoff(None), due)
}

/// The report of a handoff that did not move its sandbox, due at once.
pub(crate) fn of_handoff(
    migration: OperationId,
    sandbox: SandboxId,
    failure: HandoffFailure,
    now_ms: i64,
) -> Result<FailureReportRow> {
    let of = Of::Handoff(Some(failure.outcome));
    row(migration, sandbox, failure.reason, of, now_ms)
}

/// Owes the cell the end of a handoff, and wakes the loop that sends it.
pub(crate) fn owe_handoff<D: Driver + 'static>(
    core: &Core<D>,
    migration: OperationId,
    sandbox: SandboxId,
    failure: HandoffFailure,
) {
    let written = of_handoff(migration, sandbox, failure, core.now_ms()).and_then(|row| {
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.put_failure_report(&row))
            .context(StoreSnafu)
    });
    if let Err(error) = written {
        tracing::warn!(%sandbox, %error, "the end of a handoff was not recorded for its migration");
    }
    core.archive_tasks.wake.nudge();
}

/// Where the row of `sandbox` says a handoff left it: none while the sandbox is on its way.
fn left_at<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
) -> Result<Option<HandoffOutcome>> {
    let Some(entry) = core.row_any(sandbox)? else {
        return Ok(Some(HandoffOutcome::Ended));
    };
    if core.mobility.goes_back(sandbox) {
        return Ok(None);
    }
    Ok(match entry.state {
        NodeState::Running if entry.record.runs_again => None,
        NodeState::Running => Some(HandoffOutcome::RunningOnSource),
        NodeState::Paused | NodeState::Archiving => Some(HandoffOutcome::PausedOnSource),
        NodeState::Ended | NodeState::Quarantined => Some(HandoffOutcome::Ended),
        _ => None,
    })
}

/// Gives the sender's place back when dropped, and has the loop look at what is due.
struct Telling<D: Driver + 'static>(Engine<D>);

impl<D: Driver + 'static> Drop for Telling<D> {
    fn drop(&mut self) {
        let core = &self.0.core;
        core.telling_failures.store(false, Ordering::SeqCst);
        core.archive_tasks.wake.nudge();
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Sends the reports that are due on a thread of its own, where `next` (the time the next
    /// one is due) has come and no thread sends them. Answers how long the loop may sleep for
    /// them: none where the end of a thread wakes it, or none is owed.
    pub(crate) fn dispatch_failures(
        &self,
        next: Option<i64>,
        now_ms: i64,
        running: &mut Threads,
    ) -> Option<Duration> {
        let next = next?;
        let core = &self.core;
        if core.telling_failures.load(Ordering::SeqCst) {
            return None;
        }
        if next > now_ms {
            let wait = u64::try_from(next.saturating_sub(now_ms)).unwrap_or(0);
            return Some(Duration::from_millis(wait));
        }
        core.telling_failures.store(true, Ordering::SeqCst);
        let telling = Telling(self.clone());
        let started = running.run("engine-failures", move || {
            if telling.0.tell_failures().is_err() {
                std::thread::sleep(REST);
            }
        });
        (!started).then_some(REST)
    }

    /// Tells the cell of the archives and handoffs that ended without a commit and are due:
    /// answers how many it is done with. Where it does not answer, the rest waits too.
    pub fn report_failures(&self) -> usize {
        self.tell_failures().unwrap_or(0)
    }

    fn tell_failures(&self) -> Result<usize> {
        let pass = || {
            let core = &self.core;
            let now = core.now_ms();
            let due = (core.store.node())
                .read(|view| view.failure_reports_due(now, TOLD_AT_ONCE))
                .context(StoreSnafu)?;
            let (mut told, mut away) = (0, false);
            for report in due {
                let done = !away
                    && self.tell_failure(&report).unwrap_or_else(|error| {
                        tracing::info!(operation = %report.operation_id, %error, "the control plane has not heard that no commit comes");
                        away = true;
                        false
                    });
                let again = if away { ASK_AGAIN } else { NOT_YET };
                self.record_told(&report, (!done).then_some(again))?;
                told += usize::from(done);
            }
            Ok(told)
        };
        pass().inspect_err(|error: &crate::error::EngineError| {
            tracing::warn!(%error, "the failures to tell of were not read or recorded");
        })
    }

    /// Sends one report; answers whether the cell is done with it.
    fn tell_failure(&self, row: &FailureReportRow) -> Result<bool> {
        let core = &self.core;
        let report: Report = match row.body.decode(TABLE) {
            Ok(report) => report,
            Err(error) => {
                tracing::error!(operation = %row.operation_id, %error, "a failure's report does not read: its operation ends at its deadline");
                return Ok(true);
            }
        };
        let sandbox = report.sandbox_id;
        let outcome = match report.of {
            Of::Archive => None,
            Of::Handoff(Some(outcome)) => Some(outcome),
            Of::Handoff(None) => match left_at(core, &sandbox)? {
                Some(outcome) => Some(outcome),
                None => return Ok(false),
            },
        };
        let failed = FailedCommit {
            operation: row.operation_id,
            sandbox,
            reason: report.reason,
            outcome,
        };
        core.archives
            .fail(&failed)
            .map_err(|error| crate::error::EngineError::RemoteRefused {
                what: "the report of a failed commit".to_owned(),
                reason: error.to_string(),
                retryable: true,
                location: snafu::location!(),
            })
    }

    /// Ends the report that was sent, or has it sent `again` after a wait. One that was written
    /// again meanwhile, by a rollback that ended, stays as it was written.
    fn record_told(&self, report: &FailureReportRow, again: Option<Duration>) -> Result<()> {
        let core = &self.core;
        let again = again.map(|wait| FailureReportRow {
            due_at_ms: later(core.now_ms(), wait),
            ..report.clone()
        });
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                if txn.failure_report(&report.operation_id)?.as_ref() != Some(report) {
                    return Ok(());
                }
                match &again {
                    Some(again) => txn.put_failure_report(again),
                    None => txn.delete_failure_report(&report.operation_id).map(|_| ()),
                }
            })
            .context(StoreSnafu)
    }
}

#[cfg(test)]
#[path = "failures.test.rs"]
mod tests;
