//! Reads that change nothing: a sandbox's network binding, its usage and its exports, and the
//! snapshots a tenant holds on this node.
//!
//! - **The network binding** is the run's: its revision is the row's (one until a live update
//!   moves it), `applied` while the run holds its admission, and its digest the policy the run
//!   is admitted under, or the empty binding of a run with no native network.
//! - **Usage** is one reading of a running sandbox: the VMM's own counters from the backend
//!   (zeros where the backend has no reading of a VM the node holds), and the guest's (uptime, memory, processes, its kernel's OOM kills, supervised commands, hooks)
//!   where its agent answers within the bound. A guest that does not answer leaves its part out.
//!   What crossed the guest's network interface is there where the run's admission is open and
//!   its egress worker answers within the bound. A sandbox whose SDK daemon is ready has the
//!   daemon's own figures too, asked of it for the reading; they are left out where it reports
//!   none.
//! - **Exports** are the row's export path and exports as the row keeps them.
//! - **Snapshots** are the node's checkpoints of kind `snapshot` whose artifact is the tenant's.

use std::time::{Duration, Instant};

use agentrun_domain::Size;
pub use agentrun_guest_wire::operations::MetricsResponse as GuestMetrics;
pub use agentrun_guest_wire::operations::SentryDiagnostics as GuestSentry;
pub use agentrun_guest_wire::operations::SentryLauncher as GuestSentryLauncher;
use agentrun_identity::{ArtifactId, ExecutionId, OperationId, SandboxId, TenantId};
use agentrun_net::AdmissionPhase;
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{CheckpointRecord, Core, Engine, SNAPSHOT_KIND, decode};
use crate::entry::live_row;
use crate::envd::EnvdRun;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::{HeldSlotState, NetworkState, NetworkTraffic};

/// The bound of the network's part of a usage reading.
const USAGE_NETWORK_BOUND: Duration = Duration::from_secs(1);
/// The bound of the guest's part of a usage reading.
const USAGE_GUEST_BOUND: Duration = Duration::from_secs(5);
/// The bound of the SDK daemon's part of a usage reading.
const USAGE_DAEMON_BOUND: Duration = Duration::from_secs(2);
/// The bound of a read of the guest's sentry dumps.
const SENTRY_DUMP_BOUND: Duration = Duration::from_secs(30);

/// Where a run's binding stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingPhase {
    /// The run goes on without a network, which the node tries to open again.
    Pending,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// What the SDK daemon says its sandbox uses, by the names it answers. One that leaves out any of
/// the first four reports no figures.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct DaemonFigures {
    /// The guest's CPUs.
    pub cpu_count: u32,
    /// How much of them is used, in percent.
    pub cpu_used_pct: f32,
    /// The guest's memory, in bytes.
    pub mem_total: u64,
    /// The memory in use, in bytes.
    pub mem_used: u64,
    /// The page cache, in bytes.
    pub mem_cache: Option<u64>,
    /// The root's bytes in use.
    pub disk_used: Option<u64>,
    /// The root's size, in bytes.
    pub disk_total: Option<u64>,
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
    /// The most memory the VMM had, where the host keeps it.
    pub memory_peak_bytes: Option<u64>,
    /// The bytes the VMM read from its devices and wrote to them, where the host counts them.
    pub io: Option<agentrun_vmm_driver::VmIo>,
    /// What crossed the guest's network interface, where the network plane counts it.
    pub network: Option<NetworkTraffic>,
    /// The guest's counters, where its agent answered.
    pub guest: Option<GuestMetrics>,
    /// The SDK daemon's figures, where one is ready and reported them.
    pub daemon: Option<DaemonFigures>,
    /// Since when the node's periodic check finds the agent not answering, Unix ms; none while
    /// it answers.
    pub agent_unresponsive_since_ms: Option<i64>,
}

/// One export as the row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExportEntry {
    /// The toolkit exported.
    pub toolkit: String,
    /// The directory name under the export path.
    pub name: String,
    /// The image's digest.
    pub digest: String,
    /// The image's size in bytes.
    pub size_bytes: u64,
    /// The copy of the image at the durable origin, where the export named one: a node that
    /// restores the sandbox without the image fetches it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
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
        running_run(&entry, "a network binding read")?;
        crate::entry::policy_update::view_of(core, &entry)
    }

    /// What the node's native network holds; none on a node that has none.
    pub fn network_state(&self) -> Option<NetworkState> {
        self.core.network.network_state()
    }

    /// The network slots that runs hold: of the `most` sandboxes that come after `after`.
    pub fn held_slots(&self, after: Option<SandboxId>, most: usize) -> Vec<HeldSlotState> {
        self.core.network.held_slots(after, most)
    }

    /// One usage reading of a running sandbox.
    pub fn usage(&self, sandbox: SandboxId) -> Result<UsageView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        let execution_id = running_run(&entry, "a usage read")?;
        // A VM the node holds whose backend has no reading (its leaf unreadable) answers
        // zeros rather than refusing the guest's part.
        let host = self
            .vm_usage(&sandbox)
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?
            .unwrap_or_default();
        let network = network_traffic(core, sandbox);
        let guest = guest_metrics(core, &entry);
        // The daemon is reached through the agent: one that did not answer reaches none.
        let daemon = guest.as_ref().and_then(|_| daemon_figures(core, &entry));
        let agent_unresponsive_since_ms = core
            .probes
            .lock()
            .get(&sandbox)
            .and_then(|probe| probe.unresponsive_since_ms);
        Ok(UsageView {
            sandbox_id: sandbox,
            execution_id,
            sampled_at_ms: core.now_ms(),
            cpu_usec: host.cpu_usec,
            memory_bytes: host.memory_bytes,
            memory_peak_bytes: host.memory_peak_bytes,
            io: host.io,
            network,
            guest,
            daemon,
            agent_unresponsive_since_ms,
        })
    }

    /// What the VMM of `sandbox` uses now: none where the node holds no VM of it, and none within
    /// where its backend has no reading. The registry is not locked while the host is read.
    pub(crate) fn vm_usage(
        &self,
        sandbox: &SandboxId,
    ) -> Option<Option<agentrun_vmm_driver::VmUsage>> {
        let core = &self.core;
        let reading = core
            .live
            .with(sandbox, |live| core.driver.vm_usage(&live.vm))?;
        Some(reading.and_then(agentrun_vmm_driver::UsageRead::read))
    }

    /// States what each VMM uses now and what all use together, for the scrape that follows. It
    /// reads the host once for each and once for all, so it belongs on a thread that may block, and to a scrape alone.
    pub fn note_usage(&self) {
        let core = &self.core;
        let read = core.live.sandboxes().into_iter().filter_map(|(id, ..)| {
            Some(crate::usage_series::SandboxUsage {
                usage: self.vm_usage(&id)??,
                sandbox: id.to_string().into(),
                tenant: core.row(&id)?.record.tenant_id.as_str().into(),
            })
        });
        let readings: Vec<_> = read.collect();
        crate::METRICS.show_usage(&readings);
        let all = core.driver.usage_of_all();
        if let Some(all) = all.and_then(agentrun_vmm_driver::UsageRead::read) {
            crate::METRICS.show_usage_of_all(&all);
        }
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

/// What crossed the guest's network interface, where the run's admission is open and its egress
/// worker answers within the bound.
fn network_traffic<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Option<NetworkTraffic> {
    let (_, admission) = crate::entry::admit::standing(core, &sandbox)
        .inspect_err(|error| tracing::debug!(%sandbox, %error, "a run's admission was not read"))
        .ok()?
        .filter(|(phase, _)| *phase == AdmissionPhase::Open)?;
    core.network
        .usage(&admission, Instant::now() + USAGE_NETWORK_BOUND)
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

/// The figures of the SDK daemon of `entry`'s guest; none without a ready daemon, and none from
/// one that does not report them.
fn daemon_figures<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
) -> Option<DaemonFigures> {
    let run = EnvdRun::of(&entry.record).filter(EnvdRun::is_ready)?;
    let (backend, generation) = core.live.filed(&entry.sandbox_id)?;
    let target = core.target(entry, backend, generation)?;
    let answer =
        core.guest
            .envd_metrics(&target, run.port, run.credential.text(), USAGE_DAEMON_BOUND);
    let refused = match answer {
        Ok(answer) if answer.status == 200 => match serde_json::from_str(&answer.excerpt) {
            Ok(figures) => return Some(figures),
            Err(error) => format!("its answer does not read: {error}"),
        },
        Ok(answer) => format!("it answered {}", answer.status),
        Err(error) => error.to_string(),
    };
    tracing::debug!(sandbox = %entry.sandbox_id, reason = %refused, "the SDK daemon's figures are left out");
    None
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
