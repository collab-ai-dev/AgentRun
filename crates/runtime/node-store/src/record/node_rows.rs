//! The node database's rows. Each holds the columns the store keys, indexes and compares on,
//! and a plain JSON body whose shape the subsystem that writes it owns.

use agentrun_identity::{ArtifactId, ExecutionId, NodeId, NodeTag, OperationId, SandboxId};

use crate::body::JsonBody;
use crate::record::text::text_enum;

/// A local artifact: a snapshot, a checkpoint with its recovery binding, a layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactRow {
    /// The artifact.
    pub artifact_id: ArtifactId,
    /// The artifact's kind, as the catalog names it.
    pub kind: String,
    /// When the node recorded it, Unix milliseconds.
    pub created_at_ms: i64,
    /// The catalog's record.
    pub body: JsonBody,
}

/// A registered template as the node holds it, with the document it carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateRow {
    /// The template's name; a registered template's name is its artifact ID.
    pub name: String,
    /// When the node registered it, Unix milliseconds.
    pub registered_at_ms: i64,
    /// The template's record.
    pub body: JsonBody,
}

/// The node tag of a node ID, and whether the control plane accepted it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeIdentityRow {
    /// The node ID.
    pub node_id: NodeId,
    /// Its tag.
    pub node_tag: NodeTag,
    /// Whether the control plane accepted the tag.
    pub accepted: bool,
}

/// Who waits for an archive: its due rows are read and bounded by class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ArchiveClass {
    /// A handoff: its guest is stopped until the commit is decided.
    Handoff,
    /// Any other archive: nobody waits for it.
    Archive,
}

impl ArchiveClass {
    /// Both, the one somebody waits for first.
    pub const ALL: [ArchiveClass; 2] = [ArchiveClass::Handoff, ArchiveClass::Archive];

    pub(crate) const fn number(self) -> i64 {
        match self {
            ArchiveClass::Handoff => 0,
            ArchiveClass::Archive => 1,
        }
    }

    pub(crate) const fn of_number(number: i64) -> ArchiveClass {
        match number {
            0 => ArchiveClass::Handoff,
            _ => ArchiveClass::Archive,
        }
    }
}

/// A paused sandbox's archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveRow {
    /// The paused sandbox.
    pub sandbox_id: SandboxId,
    /// The checkpoint archived.
    pub artifact_id: ArtifactId,
    /// The archive's stage.
    pub stage: String,
    /// The attempt count.
    pub attempt: u32,
    /// When the archive's next step is due, Unix milliseconds.
    pub next_at_ms: i64,
    /// The archive's record.
    pub body: JsonBody,
    /// Who waits for the archive.
    pub class: ArchiveClass,
}

text_enum! {
    /// Who owns a pending memory encode.
    EncodeOwner {
        /// A pause: one encode per pausing sandbox.
        Pause => "pause",
        /// A fork's source.
        ForkSource => "fork_source",
    }
}

/// An encode of sealed memory still owed, and its selected result once it finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryEncodeRow {
    /// The checkpoint whose memory is encoded.
    pub artifact_id: ArtifactId,
    /// The sandbox that owns it.
    pub sandbox_id: SandboxId,
    /// Who owns it.
    pub owner: EncodeOwner,
    /// The encode's record, with the selected result once it finished.
    pub body: JsonBody,
}

/// A checkpoint of a committed archive kept as a refetchable copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptCopyRow {
    /// The checkpoint; deleted with its artifact row.
    pub artifact_id: ArtifactId,
    /// When it was kept, Unix milliseconds.
    pub kept_at_ms: i64,
    /// For a copy that other nodes were told to read: when to ask the cell next whether one still
    /// needs it, Unix milliseconds. Neither its age nor a full disk ends such a copy.
    pub ask_at_ms: Option<i64>,
    /// The copy's record.
    pub body: JsonBody,
}

/// The word an operation of the cell waits for: its archive, or its handoff, will not commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureReportRow {
    /// The operation: an archived pause, or a migration.
    pub operation_id: OperationId,
    /// When it is sent next, Unix milliseconds.
    pub due_at_ms: i64,
    /// The report's record.
    pub body: JsonBody,
}

/// A publication the node owes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationIntentRow {
    /// The artifact published.
    pub artifact_id: ArtifactId,
    /// The phase, changed by compare-and-set.
    pub phase: String,
    /// The latest change, Unix milliseconds.
    pub updated_at_ms: i64,
    /// When the publication ended, Unix milliseconds; retention counts from it.
    pub ended_at_ms: Option<i64>,
    /// The publication's record.
    pub body: JsonBody,
}

/// A table whose rows claim checkpoint directories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaimTable {
    /// The artifacts.
    Artifacts,
    /// The publication jobs.
    PublicationIntents,
}

impl ClaimTable {
    /// Every table that claims.
    pub const ALL: [ClaimTable; 2] = [ClaimTable::Artifacts, ClaimTable::PublicationIntents];

    /// The table's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            ClaimTable::Artifacts => "artifacts",
            ClaimTable::PublicationIntents => "publication_intents",
        }
    }

    /// The table a name names.
    pub fn parse(text: &str) -> Option<ClaimTable> {
        ClaimTable::ALL
            .into_iter()
            .find(|table| table.as_str() == text)
    }
}

/// A row of a [`ClaimTable`] as it is stored, whatever its columns hold: one that does not
/// decode is still seen, with its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredClaim {
    /// The row's table.
    pub table: ClaimTable,
    /// The row's key.
    pub key: String,
    /// The artifact's kind, or the job's phase.
    pub state: String,
    /// The body's bytes.
    pub body: Vec<u8>,
}

/// A disk capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootfsCutRow {
    /// The operation that cut it.
    pub operation_id: OperationId,
    /// The sandbox cut.
    pub sandbox_id: SandboxId,
    /// The cut's phase.
    pub phase: String,
    /// The cut's record.
    pub body: JsonBody,
}

/// A sandbox's disk publication head, changed by compare-and-set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootfsHeadRow {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The execution the head belongs to.
    pub execution_id: ExecutionId,
    /// The revision.
    pub revision: u64,
    /// The head's record.
    pub body: JsonBody,
}

/// An object recorded as a reclamation candidate before it is published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootfsObjectRow {
    /// The object's digest.
    pub digest: String,
    /// When it was recorded, Unix milliseconds.
    pub recorded_at_ms: i64,
    /// The object's record.
    pub body: JsonBody,
}

/// A mount session: a provider's session that attachments of one or more sandboxes use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountSessionRow {
    /// The session.
    pub session_id: String,
    /// When the session was opened, Unix milliseconds.
    pub opened_at_ms: i64,
    /// The session's record.
    pub body: JsonBody,
}

/// A mount of a sandbox attached to a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountAttachmentRow {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The mount's name.
    pub mount_name: String,
    /// The session it is attached to.
    pub session_id: String,
    /// The attachment's record.
    pub body: JsonBody,
}

/// A content pin of a mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountPinRow {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The mount's name.
    pub mount_name: String,
    /// The pinned content's digest.
    pub digest: String,
    /// When it was pinned, Unix milliseconds.
    pub pinned_at_ms: i64,
}

/// A protected sandbox's replica.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaRow {
    /// The protected sandbox.
    pub sandbox_id: SandboxId,
    /// The tenancy protected.
    pub tenancy: u64,
    /// The round.
    pub round: u64,
    /// The held checkpoint.
    pub held_artifact: Option<ArtifactId>,
    /// The checkpoint of the round in flight.
    pub flight_artifact: Option<ArtifactId>,
    /// When the next round is due, Unix milliseconds.
    pub next_at_ms: i64,
    /// When the latest round committed, Unix milliseconds.
    pub committed_at_ms: Option<i64>,
    /// The replica's record: the held checkpoint's execution, the CPU mark and the stage.
    pub body: JsonBody,
}

/// A collector condemnation the node holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CondemnationRow {
    /// The origin condemned.
    pub origin_id: String,
    /// The condemnation's number.
    pub condemnation_id: u64,
    /// Whether the node acknowledged it.
    pub acknowledged: bool,
    /// The condemnation's record.
    pub body: JsonBody,
}

/// An attempt that owns peer-held recovery closures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustodyRow {
    /// The attempt.
    pub attempt_id: String,
    /// The custody's phase.
    pub phase: String,
    /// The latest change, Unix milliseconds.
    pub updated_at_ms: i64,
    /// When the release was journaled, Unix milliseconds; retention counts from it.
    pub released_at_ms: Option<i64>,
    /// The custody's record.
    pub body: JsonBody,
}

/// A checkpoint an attempt holds in custody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustodyCheckpointRow {
    /// The checkpoint.
    pub artifact_id: ArtifactId,
    /// The attempt that holds it.
    pub attempt_id: String,
    /// The checkpoint's record.
    pub body: JsonBody,
}
