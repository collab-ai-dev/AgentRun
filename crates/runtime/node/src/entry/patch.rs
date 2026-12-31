//! Patch: a running or paused sandbox's labels, replaced, and the named members of its lifecycle
//! policy, in one write with the operation. The members are laid over the row under its lock, so
//! two patches at once both hold. A lifecycle patch restarts nothing: the running deadline stands
//! where it is, and the new policy rules from the next start, touch or resume on.

use std::collections::BTreeMap;

use agentrun_identity::SandboxId;
use agentrun_mounts::Unattended;
use agentrun_node_store::{ExpiryAction, LifecycleRecord, WriterUse};
use agentrun_vmm_driver::Driver;

use crate::engine::{Access, Engine, OperationRequest, applied, begin, replay};
use crate::entry::{Command, Mutation, SandboxView, check_accepts, check_run, live_row};
use crate::error::{EngineError, NotCapturableSnafu, Result};

/// The most labels a sandbox carries.
const MAX_LABELS: usize = 128;

/// The members of a lifecycle policy that change; one that is none stays as the row has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecyclePatch {
    /// The running time.
    pub ttl_secs: Option<u64>,
    /// What the deadline does.
    pub on_expiry: Option<ExpiryAction>,
    /// The pause kind an expiry's pause takes.
    pub expiry_pause_kind: Option<String>,
    /// Whether a connection resumes a paused sandbox.
    pub auto_resume: Option<bool>,
    /// The idle time after which the node pauses the sandbox; 0 disables it.
    pub idle_timeout_secs: Option<u64>,
}

impl LifecyclePatch {
    /// The patch over `row`. A pause kind is an expiry's that pauses: with one that kills it is
    /// refused where the patch names it, and dropped where the row had it.
    fn over(self, row: &LifecycleRecord) -> Result<LifecycleRecord> {
        let on_expiry = self.on_expiry.unwrap_or(row.on_expiry);
        let pauses = on_expiry == ExpiryAction::Pause;
        if self.expiry_pause_kind.is_some() && !pauses {
            return Err(EngineError::Unsupported {
                what: "expiry_pause_kind without an expiry that pauses".to_owned(),
                location: snafu::location!(),
            });
        }
        let kept = row.expiry_pause_kind.clone().filter(|_| pauses);
        Ok(LifecycleRecord {
            ttl_secs: self.ttl_secs.or(row.ttl_secs),
            on_expiry,
            expiry_pause_kind: self.expiry_pause_kind.or(kept),
            auto_resume: self.auto_resume.unwrap_or(row.auto_resume),
            idle_timeout_secs: self.idle_timeout_secs.or(row.idle_timeout_secs),
        })
    }
}

/// A patch of a sandbox's labels and lifecycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The labels that replace the row's; none keeps them.
    pub labels: Option<BTreeMap<String, String>>,
    /// What changes of the lifecycle policy; none keeps it.
    pub lifecycle: Option<LifecyclePatch>,
}

impl<D: Driver + 'static> Engine<D> {
    /// Patches a running or paused sandbox's labels and lifecycle policy.
    pub fn patch(&self, sandbox: SandboxId, request: PatchRequest) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = request.mutation;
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
        check_accepts(core, &entry, Command::Patch)?;
        check_run(&entry, mutation.run)?;
        let now = core.now_ms();
        let mut patched = entry.to_draft();
        patched.updated_at_ms = now;
        if let Some(labels) = request.labels {
            patched.record.labels = labels;
        }
        if let Some(lifecycle) = request.lifecycle {
            let lifecycle = lifecycle.over(&entry.record.lifecycle)?;
            core.admit_expiry(lifecycle.expiry_pause_kind.as_deref())?;
            let unattended = Unattended {
                expiry_pause: lifecycle.on_expiry == ExpiryAction::Pause,
                idle_pause: lifecycle.idle_timeout_secs.is_some_and(|secs| secs > 0),
                replicas: false,
            };
            if let Err(reason) = core.mounts.check_unattended(sandbox, unattended) {
                return NotCapturableSnafu { sandbox, reason }.fail();
            }
            crate::entry::versioned::check_lifecycle(
                crate::entry::versioned::kept_of(&entry.record)?,
                lifecycle.on_expiry,
                lifecycle.expiry_pause_kind.as_deref(),
            )?;
            patched.record.lifecycle = lifecycle;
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
