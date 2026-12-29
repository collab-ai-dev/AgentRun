//! The operation journal's records.

use agentrun_error::Disposition;
use agentrun_identity::{OperationId, RosterSequence, SandboxId, SemanticDigest};
use serde::{Deserialize, Serialize};

use crate::record::section::Section;
use crate::record::text::{disposition, text_enum};

text_enum! {
    /// The kinds of operation the journal records. Other commands keep their replay elsewhere:
    /// a create in its row, a take in the row it took, a replica round in its replica.
    OperationKind {
        /// A pause, a node's own pause included.
        Pause => "pause",
        /// A fork's capture of its source.
        ForkSource => "fork_source",
        /// A local resume.
        Resume => "resume",
        /// A rollback.
        Rollback => "rollback",
        /// A restore attempt.
        Restore => "restore",
        /// A materialization.
        Materialize => "materialize",
        /// A touch.
        Touch => "touch",
        /// A kill.
        Kill => "kill",
        /// A patch.
        Patch => "patch",
        /// A template publication, recorded only once it ended.
        TemplatePublish => "template_publish",
        /// A resize; a grow is recorded with its charge before anything changes.
        Resize => "resize",
        /// An update of the sandbox environment, recorded once the guest holds it.
        Environment => "environment",
        /// A restart of the template's application, recorded with its outcome.
        Application => "application",
        /// A live network policy update, journaled before its first kernel change.
        NetworkPolicy => "network_policy",
        /// A take of warm stock that failed and left its stock to nobody, recorded only then.
        Take => "take",
        /// A disk version: one recorded, amended or deleted, or new rules. The row of one that
        /// is being recorded is open from before its cut to after its record.
        DiskVersion => "disk_version",
    }
}

text_enum! {
    /// The phase of an operation.
    OperationPhase {
        /// Accepted; nothing ran yet.
        Prepared => "prepared",
        /// The capture runs.
        Checkpointing => "checkpointing",
        /// The checkpoint is sealed.
        Sealed => "sealed",
        /// The restore runs.
        Restoring => "restoring",
        /// The operation applied.
        Applied => "applied",
        /// The operation failed.
        Failed => "failed",
    }
}

/// Whether the guest's filesystems were frozen before the snapshot: the seal may run in a later
/// process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuiesceRecord {
    /// The filesystems were frozen.
    pub frozen: bool,
}

/// The record an operation's body holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationRecord {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The kind.
    pub kind: OperationKind,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<Section>,
    /// The request's semantic digest; a replay under another digest is a conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<SemanticDigest>,
    /// The phase.
    pub phase: OperationPhase,
    /// The disposition, once one is known.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "disposition")]
    pub disposition: Option<Disposition>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Section>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Section>,
    /// The quiesce record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiesce: Option<QuiesceRecord>,
    /// The publication encoding the operation was admitted under, which its seal, its
    /// publication and any recovery reuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<Section>,
}

/// A committed operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationEntry {
    /// The operation.
    pub operation_id: OperationId,
    /// The client's request operation, for an attempt.
    pub request_operation_id: Option<OperationId>,
    /// When it finished, Unix milliseconds; `None` while in flight.
    pub completed_at_ms: Option<i64>,
    /// The roster sequence of the record its disposition carries.
    pub seq: Option<RosterSequence>,
    /// The record.
    pub record: OperationRecord,
}

impl OperationEntry {
    /// Whether the operation is still in flight.
    pub fn in_flight(&self) -> bool {
        self.completed_at_ms.is_none()
    }

    /// The draft that writes this entry again.
    pub fn to_draft(&self) -> OperationDraft {
        OperationDraft {
            operation_id: self.operation_id,
            request_operation_id: self.request_operation_id,
            completed_at_ms: self.completed_at_ms,
            record: self.record.clone(),
        }
    }
}

/// An operation as a step means to write it, without the roster sequence its transaction
/// assigns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationDraft {
    /// The operation.
    pub operation_id: OperationId,
    /// The client's request operation, for an attempt.
    pub request_operation_id: Option<OperationId>,
    /// When it finished; `None` while in flight.
    pub completed_at_ms: Option<i64>,
    /// The record.
    pub record: OperationRecord,
}

impl OperationDraft {
    pub(crate) fn into_entry(self, seq: Option<RosterSequence>) -> OperationEntry {
        OperationEntry {
            operation_id: self.operation_id,
            request_operation_id: self.request_operation_id,
            completed_at_ms: self.completed_at_ms,
            seq,
            record: self.record,
        }
    }
}
