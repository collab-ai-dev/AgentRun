//! Patch: a running or paused sandbox's labels and lifecycle policy, replaced in one write with
//! the operation. A lifecycle patch restarts nothing: the running deadline stands where it is,
//! and the new policy rules from the next start, touch or resume on.

use std::collections::BTreeMap;

use agentrun_identity::SandboxId;
use agentrun_node_store::{LifecycleRecord, WriterUse};
use agentrun_vmm_driver::Driver;

use crate::engine::{Access, Engine, OperationRequest, applied, begin, replay};
use crate::entry::{
    Command, LifecyclePolicy, Mutation, SandboxView, check_accepts, check_run, live_row,
};
use crate::error::{EngineError, Result};

/// The most labels a sandbox carries.
const MAX_LABELS: usize = 128;

/// A patch of a sandbox's labels and lifecycle: each named part replaces the row's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The labels that replace the row's; none keeps them.
    pub labels: Option<BTreeMap<String, String>>,
    /// The lifecycle policy that replaces the row's; none keeps it.
    pub lifecycle: Option<LifecyclePolicy>,
}

impl<D: Driver + 'static> Engine<D> {
    /// Patches a running or paused sandbox's labels and lifecycle policy.
    pub fn patch(&self, sandbox: SandboxId, request: PatchRequest) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = request.mutation;
        let _lock = core.lock(sandbox, Access::Mutate)?;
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
        if request
            .labels
            .as_ref()
            .is_some_and(|labels| labels.len() > MAX_LABELS)
        {
            return Err(EngineError::invalid(format!(
                "a sandbox carries at most {MAX_LABELS} labels"
            )));
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(&entry, Command::Patch)?;
        check_run(&entry, mutation.run)?;
        let now = core.now_ms();
        let mut patched = entry.to_draft();
        patched.updated_at_ms = now;
        if let Some(labels) = request.labels {
            patched.record.labels = labels;
        }
        if let Some(lifecycle) = request.lifecycle {
            // A standalone node's default TTL stands where the policy names none, as at create.
            let ttl_secs = lifecycle
                .ttl_secs
                .or((!core.settings.managed).then_some(core.settings.default_ttl_secs));
            patched.record.lifecycle = LifecycleRecord {
                ttl_secs,
                on_expiry: lifecycle.on_expiry,
                expiry_pause_kind: lifecycle.expiry_pause_kind,
                auto_resume: lifecycle.auto_resume,
                idle_timeout_secs: lifecycle.idle_timeout_secs,
            };
        }
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Patch,
            Some(mutation.digest),
        )?;
        let done = applied(&operation, None, now);
        let row = core
            .commit(
                &mutation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(patched),
                &[done],
                None,
            )?
            .ok_or_else(|| EngineError::invalid("a patch wrote no row"))?;
        Ok(self.view(row))
    }
}

#[cfg(test)]
#[path = "patch.test.rs"]
mod tests;
