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
//! - **Record.** Once the build sandbox ended, the first reads of a checkpoint sealed as the
//!   artifact the cell named, which its publication carries to other nodes, are recorded where
//!   the node records them (`recorder`). A node's own startup checkpoint is restored only here,
//!   from its image, and records nothing. Where the template names commands, a record that fails
//!   fails the build: without it each sandbox would read what they read page by page.

use std::time::Duration;

use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_vmm_driver::Driver;

use crate::engine::Engine;
use crate::entry::prime::StartupPrime;
use crate::entry::recorder::FirstCalls;
use crate::entry::{LifecyclePolicy, Mutation, SnapshotRequest};
use crate::error::Result;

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
    /// checkpoint: the commands of `prime`, the startup steps, then an online capture sealed as
    /// `artifact` (else as the capture's own), running the guest's `before_checkpoint` hook where
    /// `hooks` says. The sandbox ends whether or not the capture succeeded. Answers the
    /// checkpoint.
    pub fn capture_startup(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        artifact: Option<ArtifactId>,
        hooks: bool,
        prime: Option<&StartupPrime>,
    ) -> Result<ArtifactId> {
        // The recorder runs under the build's network and asks its application's readiness check
        // again: the build's row names both, and goes with the build.
        let row = self.core.row_any(&sandbox).ok().flatten();
        let network = (row.as_deref()).and_then(crate::entry::admit::binding_of);
        let readiness = match &row {
            Some(row) => crate::entry::disk_pause::BootRecord::of(&row.record)?,
            None => None,
        }
        .and_then(|boot| boot.application)
        .map(|application| application.readiness);
        let primed = prime.map_or(Ok(()), |prime| self.prime_build(sandbox, operation, prime));
        let stepped = primed.and_then(|()| self.startup_steps(sandbox, operation));
        let captured = stepped.and_then(|()| {
            let request = SnapshotRequest {
                mutation: derived(operation, "startup-capture"),
                hook_timeout_ms: None,
            };
            let capture = agentrun_mounts::CaptureKind::TemplatePublication;
            self.snapshot_as(sandbox, request, artifact, hooks, capture)
        });
        self.end_build(sandbox, operation);
        let captured = captured?.artifact_id;
        if artifact.is_some() {
            let first = FirstCalls {
                readiness: readiness.as_ref(),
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
