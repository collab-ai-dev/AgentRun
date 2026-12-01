//! Delete of a row: cleanup of a row that holds no run, optionally only at an exact run. It is
//! not a kill: a row that may hold a VM is refused.

use agentrun_identity::{ExecutionGeneration, SandboxId};
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, Engine};
use crate::entry::{Command, check_accepts};
use crate::error::{EngineError, NotFoundSnafu, Result, StoreSnafu};

impl<D: Driver + 'static> Engine<D> {
    /// Removes an ended row; with `generation`, only where the row is at that generation.
    /// Answers whether a row went.
    pub fn delete_row(
        &self,
        sandbox: SandboxId,
        generation: Option<ExecutionGeneration>,
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let entry = core
            .row_any(&sandbox)?
            .ok_or_else(|| NotFoundSnafu { sandbox }.build())?;
        check_accepts(&entry, Command::DeleteRow)?;
        if let Some(generation) = generation
            && entry.record.execution_generation != generation
        {
            return Err(EngineError::StaleRun {
                sandbox,
                location: snafu::location!(),
            });
        }
        core.check_alive()?;
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
            .context(StoreSnafu)
    }
}
