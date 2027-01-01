//! Touch: a running sandbox's last change becomes now, which restarts its idle timer, and its
//! running deadline becomes now plus its TTL, in one write with its operation.

use agentrun_identity::SandboxId;
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;

use crate::engine::{Access, Engine, OperationRequest, applied, begin, replay};
use crate::entry::{
    Command, Mutation, SandboxView, check_accepts, check_run, live_row, running_deadline,
};
use crate::error::{EngineError, Result};

impl<D: Driver + 'static> Engine<D> {
    /// Extends a running sandbox: its idle timer and its running deadline start again now.
    pub fn touch(&self, sandbox: SandboxId, mutation: Mutation) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        let _lock = core.lock(sandbox, Access::Beside)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            replay(&entry)?;
            return Ok(self.view(live_row(core, sandbox)?));
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Touch)?;
        check_run(&entry, mutation.run)?;
        let now = core.now_ms();
        let mut touched = entry.to_draft();
        touched.updated_at_ms = now;
        touched.record.deadline_ms = running_deadline(core, entry.record.lifecycle.ttl_secs, now);
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Touch,
            Some(mutation.digest),
        )?;
        let done = applied(&operation, None, now);
        let row = core
            .commit(
                &mutation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(touched),
                &[done],
                None,
            )?
            .ok_or_else(|| EngineError::invalid("a touch wrote no row"))?;
        Ok(self.view(row))
    }
}
