//! A startup build's capture and end: the ready build sandbox settled, trimmed and shed, captured
//! as a fork source with no children, and ended whether or not the capture succeeded.
//!
//! - **Bound.** A build sandbox lives at most its build's budget plus [`BUILD_GRACE`], whatever
//!   lifecycle its request names: its row's deadline kills it. The node ends it as soon as the
//!   build is done with it; a kill that fails leaves the row to that bound.
//! - **Operations.** The capture and the kill journal operations of their own, derived from the
//!   build's: a node that restarts forgets the build, whose operation then has no disposition.
//! - **Prime.** The commands that the template names run once the guest is ready, before anything
//!   else of the capture (`prime`).
//! - **Hook.** The guest's `before_checkpoint` runs next, where it holds one, and an abort fails
//!   the build. What the hook writes is settled and trimmed with the rest, and nothing of it runs
//!   in the capture. The build sandbox goes on after neither: it is told of no resume.
//! - **Record.** Once the build sandbox ended, the first reads of a checkpoint sealed as the
//!   artifact the cell named, which its publication carries to other nodes, are recorded where
//!   the node records them (`recorder`). A node's own startup checkpoint is restored only here,
//!   from its image, and records nothing. Where the template names commands, a record that fails
//!   fails the build: without it each sandbox would read what they read page by page.

use std::time::Duration;

use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_vmm_driver::Driver;

use crate::engine::Engine;
use crate::entry::pause::{before_checkpoint, hook_bound};
use crate::entry::prime::StartupPrime;
use crate::entry::recorder::FirstCalls;
use crate::entry::{LifecyclePolicy, Mutation, SnapshotRequest, live_row};
use crate::error::{EngineError, Result};

/// What a build sandbox lives past its build's budget, at most.
pub const BUILD_GRACE: Duration = Duration::from_secs(300);

/// The lifecycle of a build sandbox whose build has `budget`: killed at the budget plus
/// [`BUILD_GRACE`], never paused.
pub fn build_lifecycle(budget: Duration) -> LifecyclePolicy {
    let bound = budget.saturating_add(BUILD_GRACE);
    let secs = bound.as_secs() + u64::from(bound.subsec_nanos() > 0);
    LifecyclePolicy {
        ttl_secs: Some(secs),
        on_expiry: agentrun_node_store::ExpiryAction::Kill,
        expiry_pause_kind: None,
        auto_resume: false,
        idle_timeout_secs: Some(0),
    }
}

/// What the template's own work adds to the life of its build sandbox: the commands of `prime` and
/// the `before_checkpoint` hook that the template's `start` names, each for its whole time.
pub fn build_work(start: Option<&serde_json::Value>, prime: Option<&StartupPrime>) -> Duration {
    let hook = start
        .and_then(|start| start.pointer("/hooks/before_checkpoint/timeout_ms"))
        .and_then(serde_json::Value::as_u64)
        .map_or(Duration::ZERO, Duration::from_millis);
    prime
        .map_or(Duration::ZERO, StartupPrime::bound)
        .saturating_add(hook)
}

/// An operation of a build's own step, derived from the build's operation.
fn derived(build: OperationId, what: &str) -> Mutation {
    let uuid = Uuid::now_v7();
    Mutation {
        operation_id: OperationId::from_uuid(uuid),
        digest: SemanticDigest::of_bytes(format!("{what}:{build}:{uuid}").as_bytes()),
        run: None,
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Captures the ready build sandbox `sandbox` of the build `operation` as a startup
    /// checkpoint: the commands of `prime`, the guest's `before_checkpoint` hook, the startup
    /// steps, then an online capture sealed as `artifact` (else as the capture's own). The sandbox
    /// ends whether or not the capture succeeded. Answers the checkpoint.
    pub fn capture_startup(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        artifact: Option<ArtifactId>,
        prime: Option<&StartupPrime>,
    ) -> Result<ArtifactId> {
        // The recorder runs under the build's network and asks its application's readiness check
        // again: the build's row names both, and goes with the build.
        let row = self.core.row_any(&sandbox).ok().flatten();
        let network = (row.as_deref()).and_then(crate::entry::admit::binding_of);
        let application = match &row {
            Some(row) => crate::entry::disk_pause::BootRecord::of(&row.record)?,
            None => None,
        }
        .and_then(|boot| boot.application);
        let primed = prime.map_or(Ok(()), |prime| self.prime_build(sandbox, operation, prime));
        let stepped = primed
            .and_then(|()| self.build_hook(sandbox, operation))
            .and_then(|()| self.startup_steps(sandbox, operation));
        let captured = stepped.and_then(|()| {
            let request = SnapshotRequest {
                mutation: derived(operation, "startup-capture"),
                hook_timeout_ms: None,
            };
            let capture = agentrun_mounts::CaptureKind::TemplatePublication;
            self.snapshot_as(sandbox, request, artifact, false, capture, None)
        });
        self.end_build(sandbox, operation);
        let captured = captured?.artifact_id;
        if artifact.is_some() {
            let first = FirstCalls {
                application: application.as_ref(),
                prime,
            };
            if let Err(error) = self.record_startup(captured, operation, network, first)
                && prime.is_some()
            {
                if let Err(error) = self.release_artifact(captured.tenant(), captured) {
                    tracing::warn!(artifact = %captured, %error, "the checkpoint of a failed build was not released");
                }
                return Err(error);
            }
        }
        Ok(captured)
    }

    /// Runs the `before_checkpoint` hook of the build sandbox `sandbox`, where its guest holds one.
    fn build_hook(&self, sandbox: SandboxId, operation: OperationId) -> Result<()> {
        let core = &self.core;
        let entry = live_row(core, sandbox)?;
        let target = (core.live.filed(&sandbox))
            .and_then(|(backend, generation)| core.target(&entry, backend, generation))
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?;
        let bound = hook_bound(core, None, false);
        before_checkpoint(core, &entry, &target, operation, bound).map_err(|abort| {
            EngineError::HookAborted {
                sandbox,
                reason: abort.reason,
                disks_alone_at_expiry: false,
                location: snafu::location!(),
            }
        })
    }

    /// Ends the build sandbox `sandbox` of the build `operation`, and drops its row; a kill
    /// that fails leaves the row to its deadline.
    pub fn end_build(&self, sandbox: SandboxId, operation: OperationId) {
        match self.kill(sandbox, derived(operation, "startup-end")) {
            Ok(_) => {
                if let Err(error) = self.delete_row(sandbox, None) {
                    tracing::debug!(%sandbox, %error, "a build sandbox's row stays until the sweep");
                }
            }
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a build sandbox did not end: its deadline ends it");
            }
        }
    }
}

#[cfg(test)]
#[path = "prepare.test.rs"]
mod tests;
