//! Reads that change nothing: a sandbox's network binding, its usage and its exports, and the
//! snapshots a tenant holds on this node.
//!
//! - **The network binding** is the run's: its revision is the row's (one until a live update
//!   moves it), `applied` while the run holds its admission, and its digest the policy the run
//!   is admitted under, or the empty binding of a run with no native network.
//! - **Usage** is one reading of a running sandbox: the VMM's own counters from the backend
//!   (zeros where the backend has no reading of a VM the node holds), and the guest's (uptime, memory, processes, its kernel's OOM kills, supervised commands, hooks)
//!   where its agent answers within the bound. A guest that does not answer leaves its part out.
//! - **Exports** are the row's export path and exports as the row keeps them.
//! - **Snapshots** are the node's checkpoints of kind `snapshot` whose artifact is the tenant's.

use std::time::Duration;

use agentrun_domain::Size;
pub use agentrun_guest_wire::operations::MetricsResponse as GuestMetrics;
pub use agentrun_guest_wire::operations::SentryDiagnostics as GuestSentry;
pub use agentrun_guest_wire::operations::SentryLauncher as GuestSentryLauncher;
use agentrun_identity::{ArtifactId, ExecutionId, OperationId, SandboxId, TenantId};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{CheckpointRecord, Core, Engine, SNAPSHOT_KIND, decode};
use crate::entry::live_row;
use crate::error::{EngineError, Result, StoreSnafu};

/// The bound of the guest's part of a usage reading.
const USAGE_GUEST_BOUND: Duration = Duration::from_secs(5);
/// The bound of a read of the guest's sentry dumps.
const SENTRY_DUMP_BOUND: Duration = Duration::from_secs(30);

/// Where a run's binding stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingPhase {
    /// A new revision is staged and its worker prepared.
    Preparing,
    /// The kernel committed a revision and the worker is told.
    Transferring,
    /// The worker applied the revision.
    Applied,
    /// A close is in flight.
    Closing,
    /// The binding's marks are cut.
    Closed,
}

/// A run's network binding as the row keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingView {
    /// The run.
    pub run_id: ExecutionId,
    /// The update in flight or last settled, where one ran.
    pub operation_id: Option<OperationId>,
    /// The revision the last accepted update asked for.
    pub desired_revision: u64,
    /// The revision staged and prepared, while an update runs.
    pub prepared_revision: Option<u64>,
    /// The revision the kernel enforces.
    pub active_revision: Option<u64>,
    /// The revision the worker last applied.
    pub last_applied_revision: u64,
    /// The revision the row records.
    pub recorded_revision: u64,
    /// Where it stands.
    pub phase: BindingPhase,
    /// The policy digest the active revision enforces; none for a run with no native network.
    pub active_digest: Option<String>,
    /// When the node read it, Unix milliseconds.
    pub observed_at_ms: i64,
    /// Why the last update failed.
    pub failure: Option<String>,
}

/// One usage reading of a running sandbox.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageView {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// Its run.
    pub execution_id: ExecutionId,
    /// When the node read it, Unix milliseconds.
    pub sampled_at_ms: i64,
    /// The VMM's CPU time, in microseconds.
    pub cpu_usec: u64,
    /// The VMM's resident memory, in bytes.
    pub memory_bytes: u64,
    /// The guest's counters, where its agent answered.
    pub guest: Option<GuestMetrics>,
}

/// One export as the row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportEntry {
    /// The toolkit exported.
    pub toolkit: String,
    /// The directory name under the export path.
    pub name: String,
    /// The image's digest.
    pub digest: String,
    /// The image's size in bytes.
    pub size_bytes: u64,
    /// The export table's index of the entry: the count of entries before it.
    pub index: u32,
}

/// A sandbox's export path and exports.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportsView {
    /// The guest path exports land under; none where the sandbox has no export path.
    #[serde(default)]
    pub export_path: Option<String>,
    /// The exports, in the order they were added.
    #[serde(default)]
    pub exports: Vec<ExportEntry>,
}

/// A snapshot this node holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotView {
    /// The snapshot's artifact.
    pub artifact_id: ArtifactId,
    /// The sandbox captured.
    pub sandbox_id: SandboxId,
    /// The size at the capture.
    pub size: Size,
    /// The writable disk charged, in MiB.
    pub disk_mib: u64,
    /// When the node recorded it, Unix milliseconds.
    pub created_at_ms: i64,
}

/// The binding revision a row records: one until a live update moves it.
#[derive(Clone, Debug, Default, Deserialize)]
struct RevisionOf {
    #[serde(default)]
    revision: Option<u64>,
    #[serde(default)]
    policy_digest: Option<String>,
}

fn binding_of(entry: &SandboxEntry) -> RevisionOf {
    entry
        .record
        .network
        .as_ref()
        .and_then(|section| section.decode::<RevisionOf>().ok())
        .unwrap_or_default()
}

fn running_run(entry: &SandboxEntry, what: &'static str) -> Result<ExecutionId> {
    if entry.state != NodeState::Running {
        return Err(EngineError::conflict(entry.sandbox_id, entry.state, what));
    }
    entry
        .record
        .execution_id
        .ok_or_else(|| EngineError::invalid("a running row names no execution"))
}

fn snapshot_view(row: &agentrun_node_store::ArtifactRow) -> Option<SnapshotView> {
    if row.kind != SNAPSHOT_KIND {
        return None;
    }
    let value: serde_json::Value = row.body.decode("artifacts").ok()?;
    let section = agentrun_node_store::Section::new(value)?;
    let record: CheckpointRecord = decode(&section, "a checkpoint record").ok()?;
    Some(SnapshotView {
        artifact_id: row.artifact_id,
        sandbox_id: record.sandbox_id,
        size: record.size,
        disk_mib: record.disk_mib,
        created_at_ms: row.created_at_ms,
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// The network binding of a running sandbox's run.
    pub fn network_binding(&self, sandbox: SandboxId) -> Result<BindingView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        let run_id = running_run(&entry, "a network binding read")?;
        let held = binding_of(&entry);
        let revision = held.revision.unwrap_or(1).max(1);
        Ok(BindingView {
            run_id,
            operation_id: None,
            desired_revision: revision,
            prepared_revision: None,
            active_revision: Some(revision),
            last_applied_revision: revision,
            recorded_revision: revision,
            phase: BindingPhase::Applied,
            active_digest: held.policy_digest,
            observed_at_ms: core.now_ms(),
            failure: None,
        })
    }

    /// One usage reading of a running sandbox.
    pub fn usage(&self, sandbox: SandboxId) -> Result<UsageView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        let execution_id = running_run(&entry, "a usage read")?;
        // A VM the node holds whose backend has no reading (its leaf unreadable) answers
        // zeros rather than refusing the guest's part.
        let host = core
            .live
            .with(&sandbox, |vm| core.driver.vm_usage(&vm.vm))
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?
            .unwrap_or(agentrun_vmm_driver::VmUsage {
                cpu_usec: 0,
                memory_bytes: 0,
            });
        let guest = guest_metrics(core, &entry);
        Ok(UsageView {
            sandbox_id: sandbox,
            execution_id,
            sampled_at_ms: core.now_ms(),
            cpu_usec: host.cpu_usec,
            memory_bytes: host.memory_bytes,
            guest,
        })
    }

    /// A dump of each sentry of a running sandbox's guest: only those of `containers` where
    /// named, the agent's own left out then.
    pub fn sentry_dumps(
        &self,
        sandbox: SandboxId,
        containers: Option<Vec<String>>,
    ) -> Result<Vec<GuestSentry>> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        running_run(&entry, "a sentry dump")?;
        let (backend, generation) = core.live.filed(&sandbox).ok_or_else(|| {
            EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
        })?;
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        core.guest
            .sentry_dumps(&target, containers, SENTRY_DUMP_BOUND)
            .map_err(|error| crate::restore::guest_failure(sandbox, error))
    }

    /// A sandbox's export path and exports.
    pub fn exports(&self, sandbox: SandboxId) -> Result<ExportsView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        let Some(section) = &entry.record.exports else {
            return Ok(ExportsView::default());
        };
        decode(section, "the exports")
    }

    /// The tenant's snapshots this node holds, by artifact ID.
    pub fn snapshots(&self, tenant: TenantId) -> Result<Vec<SnapshotView>> {
        let core = &self.core;
        core.check_alive()?;
        let rows = core
            .store
            .node()
            .read(|view| view.artifacts())
            .context(StoreSnafu)?;
        let mut views: Vec<SnapshotView> = rows
            .iter()
            .filter(|row| row.artifact_id.tenant() == tenant)
            .filter_map(snapshot_view)
            .collect();
        views.sort_by_key(|view| view.artifact_id.to_string());
        Ok(views)
    }

    /// One of the tenant's snapshots this node holds.
    pub fn snapshot_of(
        &self,
        tenant: TenantId,
        artifact: ArtifactId,
    ) -> Result<Option<SnapshotView>> {
        let core = &self.core;
        core.check_alive()?;
        if artifact.tenant() != tenant {
            return Ok(None);
        }
        let row = core
            .store
            .node()
            .read(|view| view.artifact(&artifact))
            .context(StoreSnafu)?;
        Ok(row.as_ref().and_then(snapshot_view))
    }
}

/// The guest's counters, where its agent answers within the bound.
fn guest_metrics<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
) -> Option<GuestMetrics> {
    let (backend, generation) = core.live.filed(&entry.sandbox_id)?;
    let target = core.target(entry, backend, generation)?;
    match core.guest.metrics(&target, USAGE_GUEST_BOUND) {
        Ok(metrics) => Some(metrics),
        Err(error) => {
            tracing::debug!(sandbox = %entry.sandbox_id, %error, "the guest's counters are left out");
            None
        }
    }
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
