//! The engine's records: the operation journal's entries as the lifecycle writes them, the
//! sections of a row the engine owns, and the checkpoint records of the node database.

use agentrun_domain::{BootShape, Size};
use agentrun_error::{Disposition, ErrorExt, InternalCode};
use agentrun_identity::{ArtifactId, ExecutionGeneration, OperationId, SandboxId, SemanticDigest};
use agentrun_node_store::{
    OperationDraft, OperationEntry, OperationKind, OperationPhase, OperationRecord, Section,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{EngineError, RecordSnafu, RecordedSnafu, Result};

/// The kind text of a checkpoint a pause sealed.
pub const CHECKPOINT_KIND: &str = "checkpoint";
/// The kind text of a checkpoint a snapshot sealed.
pub const SNAPSHOT_KIND: &str = "snapshot";

/// A section of a serializable value.
pub(crate) fn section<T: Serialize>(value: &T) -> Result<Option<Section>> {
    Section::of(value).context(RecordSnafu {
        what: "a row section",
    })
}

/// A section's value decoded.
pub(crate) fn decode<T: DeserializeOwned>(section: &Section, what: &'static str) -> Result<T> {
    section.decode().context(RecordSnafu { what })
}

/// Who owns an archive, and so what a failure does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveOwner {
    /// An archived pause the API answered: a failure ends the archive and tells the operation.
    Operation,
    /// The node's own archive after the tenant's delay: a failure arms a fresh attempt.
    Node,
    /// A handoff: the commit archives the checkpoint and assigns the plan's target in one
    /// transaction; a failure rolls the sandbox back on this node and tells the migration.
    Handoff,
}

/// A handoff a pause carries: the plan the migration fixed, carried unchanged into the commit,
/// and what the node reads of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRecord {
    /// The plan, as the cell sent it.
    pub plan: serde_json::Value,
    /// The migration it serves.
    pub migration: agentrun_identity::Uuid,
    /// A running handoff: the VM is held paused at the stop until the commit is decided.
    pub running: bool,
    /// How long after the stop the commit may still be sent, in seconds.
    pub stop_timeout_secs: u64,
    /// When the VMM paused (a running handoff) or the handoff started (a paused one), Unix
    /// milliseconds on this node's clock; 0 before.
    #[serde(default)]
    pub stopped_at_ms: i64,
    /// The deadline the run had when it stopped, Unix milliseconds, which the target keeps;
    /// none for a paused sandbox, and before the stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_deadline_ms: Option<i64>,
}

/// The archive a pause owes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArchivePlan {
    /// Who owns it.
    pub owner: ArchiveOwner,
    /// The delay after the seal, in seconds; 0 archives at once.
    pub delay_secs: u64,
}

/// The `rootfs` section the engine writes: the disk the row is charged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootfsSection {
    /// The writable disk charged, in MiB.
    pub disk_mib: u64,
    /// What stands beside the root is charged, in MiB: the row's scratch disks and the space
    /// of its disk versions; 0 where it has neither.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scratch_mib: u64,
}

/// The `disk_versions` section the engine writes: what the sandbox keeps versions of. It is in
/// the row, so it is there before the first version and while the sandbox is paused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionsSection {
    /// The data disk that keeps versions; none where versions have the root alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<VersionedDisk>,
    /// Versions may have the root.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub root: bool,
    /// The version whose root this sandbox's root began as: the sandbox is a clone of that
    /// version's root, over the same template's image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_origin: Option<agentrun_identity::DiskVersionId>,
    /// The rules in force.
    #[serde(default)]
    pub rules: agentrun_domain::VersionRules,
}

/// The data disk of a sandbox that keeps versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionedDisk {
    /// The name of its mount.
    pub mount: String,
    /// Its size, in bytes.
    pub size_bytes: u64,
    /// The version that the disk began as: the sandbox is a clone, and its first version
    /// writes down which files it began with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<agentrun_identity::DiskVersionId>,
    /// The name of that version's document at the origin, where the start brought it along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_document: Option<String>,
    /// The bytes of that document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_document_bytes: Option<u64>,
}

impl DiskVersionsSection {
    /// The size of the disks that keep versions, in bytes: the space of the versions where the
    /// rules name none.
    pub fn disks_bytes(&self, root_bytes: u64) -> u64 {
        let data = self.data.as_ref().map_or(0, |disk| disk.size_bytes);
        data.saturating_add(if self.root { root_bytes } else { 0 })
    }

    /// What the sandbox keeps versions of, as a capture is judged by.
    pub fn kept(&self) -> agentrun_mounts::KeptVersions {
        agentrun_mounts::KeptVersions {
            data_disk: self.data.is_some(),
            root: self.root,
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(mib: &u64) -> bool {
    *mib == 0
}

/// The `timing` section of a create's answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingSection {
    /// From the start's place to the row admitted.
    pub admit_ms: u64,
    /// From the row admitted to the VMM started.
    pub vmm_ms: u64,
    /// From the VMM started to the guest's answer.
    pub guest_ms: u64,
    /// The whole start.
    pub total_ms: u64,
}

/// A checkpoint the node sealed, as its `artifacts` row records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointRecord {
    /// The sandbox captured.
    pub sandbox_id: SandboxId,
    /// The operation that sealed it.
    pub operation_id: OperationId,
    /// The checkpoint's directory.
    pub directory: String,
    /// The template the sandbox started from.
    pub template: Option<String>,
    /// The boot shape every checkpoint of the VM keeps.
    pub boot_shape: BootShape,
    /// The size at the capture.
    pub size: Size,
    /// The writable disk charged, in MiB.
    pub disk_mib: u64,
    /// The memory form.
    pub memory_form: String,
    /// The guest holds a `before_checkpoint` hook.
    pub before_checkpoint: bool,
    /// The guest holds an `after_restore` hook.
    pub after_restore: bool,
    /// The agent's wire major.
    pub agent_wire: u32,
    /// The CPU template the run started as.
    pub cpu_template: String,
    /// The format of the VM's state, as its capture wrote it: a node may write another one since.
    pub restore_format: agentrun_vmm_ir::RestoreFormatKey,
    /// The name of the link the guest configured and holds in its memory: a node of another one
    /// does not restore it. None where its memory holds none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest_link: Option<String>,
    /// The startup checkpoint whose memory lies under this one's; a startup checkpoint is its
    /// own. None where the guest booted, and for a checkpoint of the disks alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_base: Option<ArtifactId>,
    /// The run's tenancy at the capture.
    pub tenancy: u64,
    /// The run's execution generation at the capture.
    pub generation: u64,
    /// The disk chain the capture retained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_chain: Option<serde_json::Value>,
    /// Its memory chain, which an encode installs from its selected result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<serde_json::Value>,
    /// The captured run's toolkit mounts, export path and exports, which a create from the
    /// checkpoint takes at their indexes and its publication carries; none where it had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolkits: Option<crate::entry::toolkits::ToolkitStart>,
    /// The scratch disks the capture dropped, which each restore of the checkpoint lays fresh
    /// over their bases and its guest mounts again; none where it kept them, which the chains it
    /// retained say, or had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratch: Option<Vec<agentrun_mounts::Declaration>>,
    /// The SDK daemon that the captured memory holds. None where the template runs none, for a
    /// checkpoint of the disks alone, and for one that another node captured: a start from it
    /// brings the daemon up as if nothing were known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envd: Option<crate::envd::CapturedEnvd>,
    /// The closure's files as the seal saw them: each relative name and its length. A
    /// publication lays out and checks the closure against them; none on a record written
    /// before the seal kept them, whose closure is read as it lies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Vec<(String, u64)>>,
}

/// What a lifecycle operation asked, as its journal entry keeps it: what recovery and a replay
/// read back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OperationRequest {
    /// A kill.
    Kill,
    /// A pause.
    Pause {
        /// The pause keeps the disk alone.
        filesystem_only: bool,
        /// The guest drops its clean page cache first.
        drop_page_cache: bool,
        /// The bound of the guest's hook, in milliseconds.
        hook_timeout_ms: Option<u64>,
        /// A node's own pause.
        own: bool,
        /// The artifact the checkpoint is named by.
        artifact_id: ArtifactId,
        /// The checkpoint's directory.
        directory: String,
        /// The generation of the run paused.
        generation: u64,
        /// The archive the pause owes, where it owes one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archive: Option<ArchivePlan>,
        /// The handoff the pause serves, where it serves one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handoff: Option<Box<HandoffRecord>>,
    },
    /// A local resume.
    Resume {
        /// The checkpoint restored.
        artifact_id: ArtifactId,
        /// The generation of the restored run.
        generation: u64,
        /// The template's application is replaced before the run is called running.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        restart_application: bool,
    },
    /// A snapshot: a fork source with no children.
    ForkSource {
        /// The artifact the checkpoint is named by.
        artifact_id: ArtifactId,
        /// The checkpoint's directory.
        directory: String,
        /// The digest of the child plan; a snapshot's is empty.
        child_plan: Option<String>,
        /// How long the guest may take to prepare, in milliseconds; none where it is not asked to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hook_wait_ms: Option<u64>,
    },
    /// A rollback.
    Rollback {
        /// The checkpoint restored.
        artifact_id: ArtifactId,
        /// The generation of the run replaced.
        from_generation: u64,
        /// The generation of the restored run.
        generation: u64,
    },
    /// A resize.
    Resize {
        /// The size before.
        from: Size,
        /// The size asked.
        target: Size,
    },
    /// A touch.
    Touch,
    /// A patch of labels and lifecycle.
    Patch,
    /// An update of the sandbox environment.
    Environment {
        /// The revision the guest's map reached.
        revision: u64,
    },
    /// A restart of the template's application.
    Application {
        /// The application's generation it reached.
        generation: u64,
    },
    /// A template publication, recorded only once it ended.
    TemplatePublish,
    /// A take of warm stock, recorded only where it failed and its stock is gone with it.
    Take,
    /// A disk version that is recorded, amended or deleted, or new rules of them. A take keeps
    /// the ID that it minted for its attempt: its row is open from before the cut to after the
    /// record, and a start that finds it open asks the store for that ID.
    DiskVersion {
        /// The version; none for new rules.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<agentrun_identity::DiskVersionId>,
    },
    /// A live network policy update: the admission it replaces and its replacement.
    NetworkPolicy {
        /// The binding revision it moves to.
        revision: u64,
        /// The revision that stood.
        previous_revision: u64,
        /// The admission that stood: its epoch, mark and count within the run.
        previous: (u64, u32, u64),
        /// The digest that stood.
        previous_digest: String,
        /// The replacement: its epoch, mark and count within the run.
        next: (u64, u32, u64),
        /// The digest it binds.
        next_digest: String,
    },
}

impl OperationRequest {
    /// The journal's kind of the request.
    pub fn kind(&self) -> OperationKind {
        match self {
            OperationRequest::Kill => OperationKind::Kill,
            OperationRequest::Pause { .. } => OperationKind::Pause,
            OperationRequest::Resume { .. } => OperationKind::Resume,
            OperationRequest::ForkSource { .. } => OperationKind::ForkSource,
            OperationRequest::Rollback { .. } => OperationKind::Rollback,
            OperationRequest::Resize { .. } => OperationKind::Resize,
            OperationRequest::Touch => OperationKind::Touch,
            OperationRequest::Patch => OperationKind::Patch,
            OperationRequest::Environment { .. } => OperationKind::Environment,
            OperationRequest::Application { .. } => OperationKind::Application,
            OperationRequest::TemplatePublish => OperationKind::TemplatePublish,
            OperationRequest::Take => OperationKind::Take,
            OperationRequest::NetworkPolicy { .. } => OperationKind::NetworkPolicy,
            OperationRequest::DiskVersion { .. } => OperationKind::DiskVersion,
        }
    }

    /// The request a journal entry keeps.
    pub fn of(entry: &OperationEntry) -> Result<OperationRequest> {
        let section = entry.record.request.as_ref().ok_or_else(|| {
            EngineError::ambiguous(format!(
                "operation {}: its request is missing",
                entry.operation_id
            ))
        })?;
        decode(section, "an operation's request")
    }
}

/// A failure an operation ended with, as its journal entry keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorRecord {
    /// The internal code.
    pub code: String,
    /// What happened.
    pub message: String,
    /// Whether the same request may succeed later.
    pub retryable: bool,
}

impl ErrorRecord {
    /// The record of an error.
    pub fn of<E: ErrorExt>(error: &E) -> Self {
        // The record keeps the outermost message; the log keeps the whole chain.
        tracing::warn!(error = ?error, "an operation ends with a failure");
        let code = match error.status_code() {
            agentrun_error::StatusCode::Internal(code) => code.as_str().to_owned(),
            agentrun_error::StatusCode::Public(answer) => answer.code.as_str().to_owned(),
        };
        ErrorRecord {
            code,
            message: error.to_string(),
            retryable: error.is_retryable(),
        }
    }

    /// A record of `code`.
    pub fn new(code: InternalCode, message: impl Into<String>, retryable: bool) -> Self {
        ErrorRecord {
            code: code.as_str().to_owned(),
            message: message.into(),
            retryable,
        }
    }

    /// The record as text, for a table that keeps it in a column.
    pub(crate) fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| self.message.clone())
    }

    /// The record `text` holds; text that is no record is the message of an unknown failure.
    pub(crate) fn of_text(text: &str) -> Self {
        serde_json::from_str(text)
            .unwrap_or_else(|_| ErrorRecord::new(InternalCode::Conflict, text, false))
    }

    /// The error a replay of the failed operation answers.
    pub fn to_error(&self, operation: OperationId) -> EngineError {
        let code = self.code.parse().unwrap_or(InternalCode::Conflict);
        RecordedSnafu {
            operation,
            code,
            message: self.message.clone(),
            retryable: self.retryable,
        }
        .build()
    }
}

/// A new operation in flight: phase `prepared`, no disposition.
pub(crate) fn begin(
    operation_id: OperationId,
    sandbox: SandboxId,
    request: &OperationRequest,
    digest: Option<SemanticDigest>,
) -> Result<OperationDraft> {
    Ok(OperationDraft {
        operation_id,
        request_operation_id: None,
        completed_at_ms: None,
        record: OperationRecord {
            sandbox_id: sandbox,
            kind: request.kind(),
            request: section(request)?,
            digest,
            phase: OperationPhase::Prepared,
            disposition: None,
            result: None,
            error: None,
            quiesce: None,
            encoding: None,
        },
    })
}

/// The operation moved to `phase`, still in flight.
pub(crate) fn advance(draft: &OperationDraft, phase: OperationPhase) -> OperationDraft {
    let mut next = draft.clone();
    next.record.phase = phase;
    next
}

/// The operation moved to `phase` and marked `indeterminate`, still in flight: recovery runs it
/// again.
pub(crate) fn in_doubt(draft: &OperationDraft, phase: OperationPhase) -> OperationDraft {
    let mut next = advance(draft, phase);
    next.record.disposition = Some(Disposition::Indeterminate);
    next
}

/// The operation applied, with its result.
pub(crate) fn applied(
    draft: &OperationDraft,
    result: Option<serde_json::Value>,
    now_ms: i64,
) -> OperationDraft {
    let mut next = draft.clone();
    next.record.phase = OperationPhase::Applied;
    next.record.disposition = Some(Disposition::Applied);
    next.record.result = result.and_then(Section::new);
    next.record.error = None;
    next.completed_at_ms = Some(now_ms);
    next
}

/// The operation ended without its effect, or with an effect it cannot name: `disposition`
/// says which.
pub(crate) fn failed(
    draft: &OperationDraft,
    disposition: Disposition,
    error: &ErrorRecord,
    now_ms: i64,
) -> Result<OperationDraft> {
    let mut next = draft.clone();
    next.record.phase = OperationPhase::Failed;
    next.record.disposition = Some(disposition);
    next.record.error = section(error)?;
    next.completed_at_ms = Some(now_ms);
    Ok(next)
}

/// What a replay of a journaled operation answers: its result once it applied, its failure once
/// it failed, and a retryable refusal while it is in flight.
pub(crate) fn replay(entry: &OperationEntry) -> Result<Option<serde_json::Value>> {
    if entry.in_flight() {
        return Err(EngineError::recovering(format!(
            "operation {} is in flight",
            entry.operation_id
        )));
    }
    match entry.record.phase {
        OperationPhase::Applied => Ok(entry
            .record
            .result
            .as_ref()
            .map(|result| result.value().clone())),
        _ => {
            let error = match &entry.record.error {
                Some(section) => decode::<ErrorRecord>(section, "an operation's error")?,
                None => ErrorRecord::new(
                    InternalCode::Ambiguous,
                    "the operation ended with no recorded cause",
                    true,
                ),
            };
            Err(error.to_error(entry.operation_id))
        }
    }
}

/// The next execution generation, refusing an overflow.
pub(crate) fn next_generation(generation: ExecutionGeneration) -> Result<ExecutionGeneration> {
    generation
        .next()
        .map_err(|error| EngineError::invalid(error.to_string()))
}

#[cfg(test)]
#[path = "journal.test.rs"]
mod tests;
