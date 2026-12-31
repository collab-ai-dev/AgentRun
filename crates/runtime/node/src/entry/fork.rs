//! A fork on a standalone node: one checkpoint of the parent and each child an ordinary restore
//! of it on this node, in slot order. The node drives the fork inside the request.
//!
//! The fork source is a snapshot under the fork's operation, so a retry with the same operation
//! answers the sealed checkpoint again. Each child's sandbox ID derives from the tenant, the
//! fork's operation, its slot and this node's incarnation, and its create's digest from the
//! operation and the slot: a retry answers every child already restored from its row and
//! restores the rest, a child that failed starting anew. A child this node refuses ends the fork
//! with the child's own error; the children already restored stay. A managed cell's children
//! are each a create by restore of the parent's checkpoint, placed by the fork coordinator: the
//! local one, or the published one fetched from its origin.

use agentrun_identity::{ArtifactId, SandboxId, SemanticDigest};
use agentrun_node_store::{NodeState, WriterUse};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, Engine};
use crate::entry::{
    CreateRequest, Mutation, SandboxView, SnapshotRequest, StartOptions, StartSource,
};
use crate::error::{EngineError, Result, StoreSnafu};

/// A fork on a standalone node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkRequest {
    /// The fork's mutation: its operation names the fork source and derives every child.
    pub mutation: Mutation,
    /// The children, at most the node's `fork_max`.
    pub count: u32,
    /// The bound of the parent's `before_checkpoint` hook.
    pub hook_timeout_ms: Option<u64>,
    /// What each child is created with: its budget, class, limits, lifecycle, labels and
    /// metadata. Its sandbox, source and digest are the fork's to set.
    pub child: CreateRequest,
}

/// What a fork answered: the checkpoint, every child restored in slot order, and the error of
/// the child that ended the fork, if one did.
#[derive(Debug)]
pub struct ForkOutcome {
    /// The fork source's checkpoint.
    pub artifact_id: ArtifactId,
    /// The children restored, in slot order.
    pub children: Vec<SandboxView>,
    /// The error of the child the node refused, which ended the fork.
    pub failure: Option<EngineError>,
}

impl<D: Driver + 'static> Engine<D> {
    /// Forks `parent` on this node: a snapshot under the fork's operation, then each child
    /// restored from it in slot order.
    pub fn fork(&self, parent: SandboxId, request: ForkRequest) -> Result<ForkOutcome> {
        let core = &self.core;
        core.check_alive()?;
        if request.count == 0 || request.count > core.settings.fork_max {
            return Err(EngineError::invalid(format!(
                "a fork of 1 to {} children",
                core.settings.fork_max
            )));
        }
        let source = self.fork_source(
            parent,
            SnapshotRequest {
                mutation: request.mutation,
                hook_timeout_ms: request.hook_timeout_ms,
            },
            None,
        )?;
        let artifact_id = source.artifact_id;
        let operation = request.mutation.operation_id;
        // Every child runs under its parent's network: its restored NIC is admitted as the
        // parent's was. Its guest is guarded and rests as the parent's does.
        let row = core.row_any(&parent)?;
        let network = row
            .as_ref()
            .and_then(|entry| crate::entry::admit::binding_of(entry));
        let early_kill = row.as_ref().and_then(|entry| entry.record.early_kill);
        let idle_reclaim = row.as_ref().and_then(|entry| entry.record.idle_reclaim);
        let mut children = Vec::with_capacity(usize::try_from(request.count).unwrap_or(0));
        let mut failure = None;
        for slot in 0..request.count {
            let child = SandboxId::local_fork_child(
                parent.tenant(),
                operation,
                slot,
                core.identity.instance(),
                core.identity.node_tag(),
            );
            // A child an earlier attempt failed, or a restart ended, starts anew: the caller's
            // retry is a new request, so the restart's cancel of the interrupted one goes too.
            if core
                .row_any(&child)?
                .is_some_and(|entry| entry.state == NodeState::Ended)
            {
                let _lock = core.lock(child, Access::Mutate)?;
                core.check_alive()?;
                core.store
                    .shard_for(&child)
                    .write(WriterUse::Step, |txn| {
                        txn.delete_row(&child)?;
                        txn.delete_cancellation(&child)?;
                        Ok(())
                    })
                    .context(StoreSnafu)?;
            }
            let mut create = request.child.clone();
            create.sandbox_id = child;
            create.source = StartSource::Checkpoint { artifact_id };
            create.placement_operation_id = None;
            create.target_instance = None;
            create.digest = SemanticDigest::of_bytes(format!("{operation}:{slot}").as_bytes());
            // A child waits at the restore gate for a place, rather than ending the fork.
            let options = StartOptions {
                fork_child: true,
                network: network.clone(),
                early_kill,
                idle_reclaim,
                ..StartOptions::default()
            };
            match self.create_with(&create, None, &options) {
                Ok(created) => children.push(created.sandbox),
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        Ok(ForkOutcome {
            artifact_id,
            children,
            failure,
        })
    }
}

#[cfg(test)]
#[path = "fork.test.rs"]
mod tests;
