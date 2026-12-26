//! What an ended run leaves at the control store, and how the node sees it gone.
//!
//! A run that never moved and of which no commit was sent has no anchor, and its end is the
//! node's own business. Every other run may have one, which would name the sandbox for ever: its
//! ended row says so, and the node tells the control plane until it hears that the anchor ended
//! with the run. For a run that a kill ended the one who asked for the kill writes the
//! tombstone, so the node speaks up only a while later, for the case that he could not.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::{EndOwed, PreparedRow, RowDraft, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, Core, Engine};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::EndedRun;

/// How long whoever asked for a kill has to write the tombstone himself.
const KILLER_WRITES: Duration = Duration::from_secs(60);
/// The wait before a run is told of again whose anchor cannot end yet.
const ASK_AGAIN: Duration = Duration::from_secs(30);
/// The most runs one pass tells of.
const TOLD_AT_ONCE: usize = 64;

/// Completes the ended row `draft` of a run that `kill` ended, or that ended on its own: whether
/// the store may hold an anchor of the run, and whether the node has to see it ended.
pub(crate) fn state_end<D: Driver + 'static>(
    core: &Core<D>,
    draft: &mut RowDraft,
    kill: Option<OperationId>,
) {
    let may_land = crate::entry::archive::commit_may_land(core, &draft.sandbox_id);
    let record = &mut draft.record;
    record.commit_may_land = may_land;
    let anchored = record.tenancy.0 > 0 || may_land;
    // A run that left, and one that the store itself calls deleted, leave nothing to end.
    let over_here =
        record.ended_here == Some(true) && record.end_reason.as_deref() != Some("deleted");
    record.end_owed = (anchored && over_here && core.archives.available()).then(|| {
        let wait = kill.map_or(Duration::ZERO, |_| KILLER_WRITES);
        EndOwed {
            operation: kill,
            due_ms: later(core.now_ms(), wait),
        }
    });
}

fn later(now_ms: i64, wait: Duration) -> i64 {
    now_ms.saturating_add(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX))
}

impl<D: Driver + 'static> Engine<D> {
    /// Tells the control plane of the ended runs that are due: answers how many it has settled.
    /// Where it does not answer, the rest waits for the next sweep.
    pub fn report_ends(&self) -> usize {
        let core = &self.core;
        let owed = match core.store.owed_ends(core.now_ms(), TOLD_AT_ONCE) {
            Ok(owed) => owed,
            Err(error) => {
                tracing::warn!(%error, "the ended runs to tell of do not read");
                return 0;
            }
        };
        let mut settled = 0;
        for sandbox in owed {
            match self.report_end(sandbox) {
                Ok(true) => settled += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::info!(%sandbox, %error, "the control plane has not heard of an ended run");
                    break;
                }
            }
        }
        settled
    }

    fn report_end(&self, sandbox: SandboxId) -> Result<bool> {
        let core = &self.core;
        let Some((entry, owed)) = self.owed_end(sandbox)? else {
            return Ok(false);
        };
        let run = EndedRun {
            sandbox,
            tenancy: entry.record.tenancy,
            kill: owed.operation,
            commit_may_land: entry.record.commit_may_land,
        };
        // Without the sandbox's lock: a repeat of the kill does not wait for the control plane.
        let settled =
            core.archives
                .run_ended(&run)
                .map_err(|error| EngineError::RemoteRefused {
                    what: "the report of an ended run".to_owned(),
                    reason: error.to_string(),
                    retryable: true,
                    location: snafu::location!(),
                })?;
        let _lock = core.lock(sandbox, Access::Kill)?;
        // A restore that took the sandbox back meanwhile replaced the row.
        let Some((entry, _)) = self
            .owed_end(sandbox)?
            .filter(|(now, _)| now.seq == entry.seq)
        else {
            return Ok(settled);
        };
        let mut draft = entry.to_draft();
        draft.record.end_owed = (!settled).then(|| EndOwed {
            operation: owed.operation,
            due_ms: later(core.now_ms(), ASK_AGAIN),
        });
        let row = PreparedRow::new(draft).context(StoreSnafu)?;
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.put_row(row))
            .context(StoreSnafu)?;
        Ok(settled)
    }

    /// The ended row of `sandbox` and what is owed for it.
    fn owed_end(&self, sandbox: SandboxId) -> Result<Option<(Arc<SandboxEntry>, EndOwed)>> {
        let entry = self.core.row_any(&sandbox)?;
        Ok(entry.and_then(|entry| {
            let owed = entry.record.end_owed.clone()?;
            Some((entry, owed))
        }))
    }
}

#[cfg(test)]
#[path = "ended.test.rs"]
mod tests;
