//! The sandbox row: its columns, and the sandbox record its body holds.

use std::collections::BTreeMap;

use agentrun_domain::{BootShape, IdleReclaimAsk, MemResize, SandboxClass, SandboxLimits, Size};
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, ExecutionId, OperationId, RosterSequence,
    SandboxId, SemanticDigest, Tenancy, TenantId,
};
use serde::{Deserialize, Serialize};

use crate::record::section::{SecretSection, Section};
use crate::record::state::NodeState;
use crate::record::text::{generation, tenancy, text_enum};

text_enum! {
    /// How a run started.
    StartKind {
        /// A boot from a template.
        Boot => "boot",
        /// A restore from a checkpoint.
        Restore => "restore",
    }
}

text_enum! {
    /// What a sandbox is to its node beside a tenant's sandbox.
    SandboxRole {
        /// A startup build's sandbox: a restart of the control process forgets its build, so its
        /// inventory ends it.
        Build => "build",
    }
}

text_enum! {
    /// What the node does at a running deadline.
    ExpiryAction {
        /// End the run.
        Kill => "kill",
        /// Pause the sandbox.
        Pause => "pause",
    }
}

text_enum! {
    /// How a create was served, as its answer says.
    ServedFrom {
        /// A take of warm stock.
        Warm => "warm",
        /// A restore of a snapshot.
        Snapshot => "snapshot",
        /// A boot of a template.
        Template => "template",
    }
}

/// The start source of the run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRecord {
    /// Boot or restore.
    pub kind: StartKind,
    /// The template version the run started from, as the node names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_version: Option<String>,
    /// The checkpoint a restore started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<ArtifactId>,
}

/// The lifecycle policy the row runs under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleRecord {
    /// The running time a start installs; none for no deadline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    /// What the deadline does.
    pub on_expiry: ExpiryAction,
    /// The pause kind an expiry's pause takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_pause_kind: Option<String>,
    /// Whether a connection resumes a paused sandbox.
    pub auto_resume: bool,
    /// The idle time after which the node pauses the sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_timeout_secs: Option<u64>,
}

/// The checkpoint a row stands on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRecord {
    /// The checkpoint's artifact.
    pub artifact_id: ArtifactId,
    /// The checkpoint's directory.
    pub directory: String,
    /// The form of its memory.
    pub memory_form: String,
    /// Its disk chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_chain: Option<Section>,
    /// Its memory chain, which an encode sets on the row under the shard's writer alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<Section>,
    /// The checkpoint keeps the sandbox's scratch disks: a pause to memory that stays on this
    /// node. Such a checkpoint restores here alone, and is never archived or moved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_scratch: bool,
}

/// The end of a run that the control plane has yet to hear of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndOwed {
    /// The kill that ended the run; none where the node ended it on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<OperationId>,
    /// When the control plane is told next, in Unix milliseconds.
    pub due_ms: i64,
}

/// The sandbox record a row's body holds. The row's columns (its ID, operations, state, time
/// and roster sequence) are not part of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxRecord {
    /// The owner.
    pub tenant_id: TenantId,
    /// The tenant's labels.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// The tenant's metadata.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
    /// When the sandbox was created, in Unix milliseconds: a restore on another node keeps it,
    /// and stock is created when it is taken.
    pub created_at_ms: i64,
    /// The run's tenancy.
    #[serde(with = "tenancy")]
    pub tenancy: Tenancy,
    /// The run's execution, once one started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<ExecutionId>,
    /// The node-local execution generation.
    #[serde(with = "generation")]
    pub execution_generation: ExecutionGeneration,
    /// What the VM is built with.
    pub boot_shape: BootShape,
    /// What the VM runs at.
    pub size: Size,
    /// The start source.
    pub start: StartRecord,
    /// The startup checkpoint whose memory lies under the guest's own: that of the first start,
    /// however often it was restored since. None for a guest that booted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_base: Option<ArtifactId>,
    /// The lifecycle policy.
    pub lifecycle: LifecycleRecord,
    /// The running deadline in Unix milliseconds; the largest int64 while paused.
    pub deadline_ms: i64,
    /// The archive target of the tenant policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_target: Option<String>,
    /// When a paused sandbox archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    /// The protection period.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_period_secs: Option<u64>,
    /// The recording of the guest's diagnostics the create asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Section>,
    /// Whether the guest's memory guard ends processes early, where the create said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_kill: Option<bool>,
    /// When the guest gives back its caches while its workload rests; none is never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<IdleReclaimAsk>,
    /// The policy digest, slot, slot generation and admission mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Section>,
    /// Declared mounts and their sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Section>,
    /// Toolkits and their sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolkits: Option<Section>,
    /// Exports and their sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports: Option<Section>,
    /// The checkpoint the row stands on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotRecord>,
    /// The warm key, readiness, frozen or running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warm: Option<Section>,
    /// The hooks the guest holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<Section>,
    /// The application start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<Section>,
    /// The environment epoch and revision with delivery acknowledgements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Section>,
    /// A `running` row whose guest, held stopped by a move that did not commit, is being run
    /// again: it may stand still yet, over a checkpoint that is older than what it does next. The
    /// row keeps that checkpoint until the guest is whole again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_again: bool,
    /// The VMM's ID while a VM may exist; kept on a quarantined row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_id: Option<BackendId>,
    /// That VMM shows a display: its run directory names the framebuffer and the pointer's
    /// devices. Read once, when the run starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display: bool,
    /// Why the run ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<String>,
    /// Whether the node ended the run here; unset for an end by which the sandbox left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_here: Option<bool>,
    /// The control store may hold an anchor of the ended run, or may come to hold one, although
    /// the run never moved: a commit of its archive, its handoff or a replica may have been sent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commit_may_land: bool,
    /// The run may have an anchor, and the node has not heard yet that it ended with the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_owed: Option<EndOwed>,
    /// How the create was served.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served_from: Option<ServedFrom>,
    /// The create's timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Section>,
    /// The template's content identity, frozen at the create.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_identity: Option<Section>,
    /// The agent's wire version.
    pub agent_wire: u32,
    /// The create's semantic digest, for a replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_digest: Option<SemanticDigest>,
    /// Where the guest's memory came from at its latest start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Section>,
    /// What a boot over the disk starts again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<Section>,
    /// The accepted remote memory backend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_memory: Option<Section>,
    /// The root disk's realization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rootfs: Option<Section>,
    /// The attached root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rootfs_attachment: Option<Section>,
    /// The attached filesystems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs_attachments: Option<Section>,
    /// The scratch disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratch: Option<Section>,
    /// The live filesystems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<Section>,
    /// The SDK daemon's run, with its credential: it never prints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envd: Option<SecretSection>,
    /// The phase a recovered rejection reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement_phase: Option<String>,
    /// The hook flag: a checkpoint runs the hook before it.
    pub before_checkpoint: bool,
    /// The hook flag: a restore runs the hook after it.
    pub after_restore: bool,
    /// The hook flag: the after-restore hook is still owed.
    pub after_restore_owed: bool,
    /// The CPU template the run started as.
    pub cpu_template: String,
    /// The tools image the run started with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools_image: Option<String>,
    /// The vCPUs the VM is built with, where it is resizable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcpus_max: Option<u32>,
    /// The memory resize the VM was built for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_resize: Option<MemResize>,
    /// The class the run was started as; a row that names none is latency-sensitive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<SandboxClass>,
    /// The disk and egress rates the run was started with; a row that names none is unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SandboxLimits>,
    /// What the sandbox is to the node; none for a tenant's sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<SandboxRole>,
    /// What the sandbox keeps disk versions of, and by which rules; none where it keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_versions: Option<Section>,
}

impl SandboxRecord {
    /// The checkpoint the row stands on, if any.
    pub fn checkpoint(&self) -> Option<&ArtifactId> {
        self.snapshot.as_ref().map(|snapshot| &snapshot.artifact_id)
    }

    /// The class the run was started as.
    pub fn class(&self) -> SandboxClass {
        self.class.unwrap_or(SandboxClass::LatencySensitive)
    }

    /// The disk and egress rates the run was started with.
    pub fn limits(&self) -> SandboxLimits {
        self.limits.unwrap_or(SandboxLimits::UNLIMITED)
    }
}

/// A committed sandbox row, as the store holds it decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxEntry {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The create's placement operation (managed create).
    pub placement_operation_id: Option<OperationId>,
    /// The take's operation.
    pub take_operation_id: Option<OperationId>,
    /// The node state.
    pub state: NodeState,
    /// The time of the latest step, Unix milliseconds.
    pub updated_at_ms: i64,
    /// The roster sequence of the row's latest committed change; `None` while unstamped.
    pub seq: Option<RosterSequence>,
    /// The sandbox record.
    pub record: SandboxRecord,
}

impl SandboxEntry {
    /// The draft that writes this entry again (a step starts from the entry it read).
    pub fn to_draft(&self) -> RowDraft {
        RowDraft {
            sandbox_id: self.sandbox_id,
            placement_operation_id: self.placement_operation_id,
            take_operation_id: self.take_operation_id,
            state: self.state,
            updated_at_ms: self.updated_at_ms,
            record: self.record.clone(),
        }
    }
}

/// A row as a step means to write it: the columns and the record, without the roster sequence
/// that the shard's writer mints inside its transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowDraft {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The create's placement operation.
    pub placement_operation_id: Option<OperationId>,
    /// The take's operation.
    pub take_operation_id: Option<OperationId>,
    /// The node state.
    pub state: NodeState,
    /// The step's time, Unix milliseconds.
    pub updated_at_ms: i64,
    /// The sandbox record.
    pub record: SandboxRecord,
}

impl RowDraft {
    /// The committed entry of this draft under `seq`.
    pub(crate) fn into_entry(self, seq: Option<RosterSequence>) -> SandboxEntry {
        SandboxEntry {
            sandbox_id: self.sandbox_id,
            placement_operation_id: self.placement_operation_id,
            take_operation_id: self.take_operation_id,
            state: self.state,
            updated_at_ms: self.updated_at_ms,
            seq,
            record: self.record,
        }
    }
}

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
