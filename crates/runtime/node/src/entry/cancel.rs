//! Cancel of a create: the cancel is recorded before the lock, so a create that arrives after
//! it never starts; a running attempt is cancelled; a row still being created, or quarantined,
//! is ended; a row that became ready answers `ready` with its record. The operation of a take
//! that took a sandbox answers `ready` too.

use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::{CancelRecord, NodeState, WriterUse};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::clock::after_secs;
use crate::engine::{Access, Cancels, Engine};
use crate::entry::{SandboxView, end_run};
use crate::error::{Result, StoreSnafu};

/// What a cancel of a create answered.
#[derive(Clone, Debug)]
pub enum CancelOutcome {
    /// No run of the attempt is here: it never started, or it ended.
    Ended,
    /// The attempt became ready: ending it is a kill.
    Ready(SandboxView),
}

impl<D: Driver + 'static> Engine<D> {
    /// Cancels a create attempt by its sandbox ID.
    pub fn cancel_create(
        &self,
        sandbox: SandboxId,
        placement_operation_id: Option<OperationId>,
    ) -> Result<CancelOutcome> {
        let core = &self.core;
        core.check_alive()?;
        core.attempts.cancel(&sandbox, Cancels::Create);
        let keep = core
            .settings
            .create_operation_lifetime
            .saturating_add(core.settings.max_create_budget)
            .as_secs();
        let record = CancelRecord {
            sandbox_id: sandbox,
            placement_operation_id,
            keep_until_ms: after_secs(core.now_ms(), keep),
            ended: None,
        };
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Cancellation, |txn| {
                if txn.view().cancellation(&sandbox)?.is_none() {
                    txn.put_cancellation(&record)?;
                }
                Ok(())
            })
            .context(StoreSnafu)?;
        let _lock = core.lock(sandbox, Access::Kill)?;
        let Some(entry) = core.row_any(&sandbox)? else {
            return self.cancel_take(placement_operation_id);
        };
        match entry.state {
            NodeState::Ended => self.cancel_take(placement_operation_id),
            NodeState::Creating | NodeState::Restoring | NodeState::Quarantined => {
                let operation = OperationId::new_create();
                end_run(
                    &self.core,
                    &entry,
                    &operation,
                    None,
                    Some("cancelled"),
                    true,
                )?;
                Ok(CancelOutcome::Ended)
            }
            _ => Ok(CancelOutcome::Ready(self.view(entry))),
        }
    }

    /// The end of the operation's take, where it asked one: from its commit the sandbox is the
    /// caller's, and ending it is a kill. A take not begun yet finds the cancel recorded.
    fn cancel_take(&self, operation: Option<OperationId>) -> Result<CancelOutcome> {
        let Some(operation) = operation else {
            return Ok(CancelOutcome::Ended);
        };
        // A take in flight holds the lock of the sandbox it picked until it is decided.
        let _lock = match self.core.stock.taking(&operation).flatten() {
            Some(stock) => Some(self.core.lock(stock, Access::Kill)?),
            None => None,
        };
        Ok(match self.taken_by(&operation)? {
            Some(entry) if entry.state != NodeState::Ended => {
                CancelOutcome::Ready(self.view(entry))
            }
            _ => CancelOutcome::Ended,
        })
    }
}
