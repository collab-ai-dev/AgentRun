//! The node database: what the node owns, and the records a paused row stands on.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::{ArtifactId, ExecutionId, NodeId, OperationId, SandboxId};
use rusqlite::Connection;
use snafu::IntoError;

use crate::backend::{self, SqlResult, node_sql};
use crate::error::{ConflictSnafu, Result, SqliteSnafu};
use crate::metrics::WriterUse;
use crate::readers::ReaderPool;
use crate::record::{
    ArchiveClass, ArchiveRow, ArtifactRow, CondemnationRow, CustodyCheckpointRow, CustodyRow,
    FailureReportRow, KeptCopyRow, MemoryEncodeRow, MountAttachmentRow, MountPinRow,
    MountSessionRow, NodeIdentityRow, PublicationIntentRow, ReplicaRow, RootfsCutRow,
    RootfsHeadRow, RootfsObjectRow, StoredClaim, TemplateRow,
};
use crate::writer::StoreWriter;

/// The metadata key of the operator drain.
pub const OPERATOR_DRAIN: &str = "operator_drain";

/// The node database.
pub struct NodeDatabase {
    name: Arc<str>,
    path: PathBuf,
    writer: StoreWriter,
    readers: ReaderPool,
}

impl std::fmt::Debug for NodeDatabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeDatabase")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl NodeDatabase {
    pub(crate) fn new(
        name: Arc<str>,
        path: &Path,
        writer: StoreWriter,
        readers: ReaderPool,
    ) -> Self {
        NodeDatabase {
            name,
            path: path.to_path_buf(),
            writer,
            readers,
        }
    }

    /// The database's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The database's writer.
    pub fn writer(&self) -> &StoreWriter {
        &self.writer
    }

    /// Runs `body` in one transaction under the node database's writer, held for `use_`.
    pub fn write<R>(
        &self,
        use_: WriterUse,
        body: impl FnOnce(&mut NodeTxn<'_>) -> Result<R>,
    ) -> Result<R> {
        let mut hold = self.writer.hold_for_write(use_)?;
        let writer = &self.writer;
        hold.transaction(|conn| {
            let mut txn = NodeTxn {
                view: NodeView {
                    conn,
                    name: &self.name,
                },
                writer,
            };
            body(&mut txn)
        })
    }

    /// Runs `body` over one snapshot of the database, on a reader.
    pub fn read<R>(&self, body: impl FnOnce(&NodeView<'_>) -> Result<R>) -> Result<R> {
        self.readers.snapshot(|conn| {
            body(&NodeView {
                conn,
                name: &self.name,
            })
        })
    }

    pub(crate) fn readers(&self) -> &ReaderPool {
        &self.readers
    }
}

/// The reads of the node database over one connection.
#[derive(Debug)]
pub struct NodeView<'a> {
    conn: &'a Connection,
    name: &'a str,
}

macro_rules! reads {
    ($($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $out:ty = $sql:path;)*) => {
        $(
            $(#[$meta])*
            pub fn $name(&self, $($arg: $ty),*) -> Result<$out> {
                self.run(stringify!($name), |c| $sql(c, $($arg),*))
            }
        )*
    };
}

impl NodeView<'_> {
    fn run<T>(
        &self,
        what: &'static str,
        read: impl FnOnce(&Connection) -> SqlResult<T>,
    ) -> Result<T> {
        read(self.conn).map_err(|error| {
            SqliteSnafu {
                database: self.name.to_owned(),
                what,
            }
            .into_error(error)
        })
    }

    /// A metadata value.
    pub fn metadata(&self, key: &str) -> Result<Option<String>> {
        self.run("read metadata", |c| backend::get_metadata(c, key))
    }

    /// Calls `each` with the publication intents in a phase, one in memory at a time, until it
    /// answers that it wants no more: a node keeps the ended ones for an hour, which are many.
    pub fn each_publication_intent(
        &self,
        phase: &str,
        each: impl FnMut(PublicationIntentRow) -> bool,
    ) -> Result<()> {
        self.run("each_publication_intent", |c| {
            node_sql::each_intent_in_phase(c, phase, each)
        })
    }

    /// Calls `each` with every publication intent, whatever its phase says, one in memory at a
    /// time, until it answers that it wants no more.
    pub fn every_publication_intent(
        &self,
        each: impl FnMut(PublicationIntentRow) -> bool,
    ) -> Result<()> {
        self.run("every_publication_intent", |c| {
            node_sql::every_intent(c, each)
        })
    }

    /// The operator drain, while one is held.
    pub fn operator_drain(&self) -> Result<Option<String>> {
        self.metadata(OPERATOR_DRAIN)
    }

    reads! {
        /// An artifact.
        artifact(id: &ArtifactId) -> Option<ArtifactRow> = node_sql::get_artifact;
        /// Every artifact.
        artifacts() -> Vec<ArtifactRow> = node_sql::artifacts;
        /// Every row that claims a checkpoint directory, as it is stored: each artifact, and
        /// each publication job in none of the phases `ended`.
        claims(ended: &[&str]) -> Vec<StoredClaim> = node_sql::claims;
        /// A template by its name.
        template(name: &str) -> Option<TemplateRow> = node_sql::get_template;
        /// Every template.
        templates() -> Vec<TemplateRow> = node_sql::templates;
        /// The tag of a node ID.
        identity(id: &NodeId) -> Option<NodeIdentityRow> = node_sql::get_identity;
        /// Every node ID's tag.
        identities() -> Vec<NodeIdentityRow> = node_sql::identities;
        /// A paused sandbox's archive.
        archive(sandbox: &SandboxId) -> Option<ArchiveRow> = node_sql::get_archive;
        /// Up to `limit` archives of `class` due at `now_ms`, earliest first.
        archives_due(class: ArchiveClass, now_ms: i64, limit: usize) -> Vec<ArchiveRow> = node_sql::archives_due;
        /// When the next archive after `now_ms` is due: none where every archive is due already.
        next_archive_due(now_ms: i64) -> Option<i64> = node_sql::next_archive_due;
        /// The archives of a checkpoint.
        archives_of_artifact(id: &ArtifactId) -> Vec<ArchiveRow> = node_sql::archives_of_artifact;
        /// Every archive.
        archives() -> Vec<ArchiveRow> = node_sql::archives;
        /// A pending memory encode.
        memory_encode(id: &ArtifactId) -> Option<MemoryEncodeRow> = node_sql::get_encode;
        /// The encode a pausing sandbox owns.
        pausing_encode(sandbox: &SandboxId) -> Option<MemoryEncodeRow> = node_sql::pausing_encode;
        /// Every pending memory encode.
        memory_encodes() -> Vec<MemoryEncodeRow> = node_sql::encodes;
        /// A kept copy.
        kept_copy(id: &ArtifactId) -> Option<KeptCopyRow> = node_sql::get_kept;
        /// Up to `limit` kept copies kept before `cutoff_ms`, oldest first, without those that
        /// other nodes were told to read.
        kept_copies_before(cutoff_ms: i64, limit: usize) -> Vec<KeptCopyRow> = node_sql::kept_before;
        /// Up to `limit` kept copies that the cell is to be asked about by `now_ms`.
        kept_copies_to_ask(now_ms: i64, limit: usize) -> Vec<KeptCopyRow> = node_sql::kept_to_ask;
        /// How many kept copies other nodes were told to read.
        kept_for_others() -> u64 = node_sql::kept_for_others;
        /// The report owed to an operation.
        failure_report(id: &OperationId) -> Option<FailureReportRow> = node_sql::get_failure;
        /// Up to `limit` failure reports due at `now_ms`, earliest first.
        failure_reports_due(now_ms: i64, limit: usize) -> Vec<FailureReportRow> = node_sql::failures_due;
        /// When the next failure report is due.
        next_failure_report() -> Option<i64> = node_sql::next_failure;
        /// A publication intent.
        publication_intent(id: &ArtifactId) -> Option<PublicationIntentRow> = node_sql::get_intent;
        /// The publication intents in a phase.
        publication_intents_in(phase: &str) -> Vec<PublicationIntentRow> = node_sql::intents_in_phase;
        /// A disk cut.
        rootfs_cut(id: &OperationId) -> Option<RootfsCutRow> = node_sql::get_cut;
        /// The disk cuts in a phase.
        rootfs_cuts_in(phase: &str) -> Vec<RootfsCutRow> = node_sql::cuts_in_phase;
        /// The disk cuts of a sandbox.
        rootfs_cuts_of(sandbox: &SandboxId) -> Vec<RootfsCutRow> = node_sql::cuts_of_sandbox;
        /// A sandbox's disk publication head.
        rootfs_head(sandbox: &SandboxId) -> Option<RootfsHeadRow> = node_sql::get_head;
        /// Every sandbox's disk publication head.
        rootfs_heads() -> Vec<RootfsHeadRow> = node_sql::heads;
        /// A reclamation candidate.
        rootfs_object(digest: &str) -> Option<RootfsObjectRow> = node_sql::get_object;
        /// Up to `limit` reclamation candidates recorded before `cutoff_ms`, oldest first.
        rootfs_objects_before(cutoff_ms: i64, limit: usize) -> Vec<RootfsObjectRow> = node_sql::objects_before;
        /// A mount session.
        mount_session(id: &str) -> Option<MountSessionRow> = node_sql::get_session;
        /// Every mount session.
        mount_sessions() -> Vec<MountSessionRow> = node_sql::sessions;
        /// A mount attachment.
        mount_attachment(sandbox: &SandboxId, mount: &str) -> Option<MountAttachmentRow> = node_sql::get_attachment;
        /// Every mount attachment, by sandbox and mount.
        mount_attachments() -> Vec<MountAttachmentRow> = node_sql::attachments;
        /// The mount attachments of a sandbox.
        mount_attachments_of(sandbox: &SandboxId) -> Vec<MountAttachmentRow> = node_sql::attachments_of_sandbox;
        /// The mount attachments of a session.
        mount_attachments_of_session(session: &str) -> Vec<MountAttachmentRow> = node_sql::attachments_of_session;
        /// The mount pins of a sandbox.
        mount_pins_of(sandbox: &SandboxId) -> Vec<MountPinRow> = node_sql::pins_of_sandbox;
        /// Whether a sandbox still holds a mount: an attachment or a pin.
        holds_mounts(sandbox: &SandboxId) -> bool = node_sql::holds_mounts;
        /// A replica.
        replica(sandbox: &SandboxId) -> Option<ReplicaRow> = node_sql::get_replica;
        /// Up to `limit` replicas due at `now_ms`, earliest first.
        replicas_due(now_ms: i64, limit: usize) -> Vec<ReplicaRow> = node_sql::replicas_due;
        /// Whether a replica holds an artifact or has it in flight.
        replica_holds(id: &ArtifactId) -> bool = node_sql::replica_holds;
        /// A condemnation.
        condemnation(origin: &str, id: u64) -> Option<CondemnationRow> = node_sql::get_condemnation;
        /// Every condemnation.
        condemnations() -> Vec<CondemnationRow> = node_sql::condemnations;
        /// A custody row.
        custody(attempt: &str) -> Option<CustodyRow> = node_sql::get_custody;
        /// Up to `limit` custody rows not released, by attempt after `after`.
        custody_page(after: &str, limit: usize) -> Vec<CustodyRow> = node_sql::custody_page;
        /// Up to `limit` custody rows released before `cutoff_ms`, earliest release first.
        custody_released_before(cutoff_ms: i64, limit: usize) -> Vec<CustodyRow> = node_sql::custody_released_before;
        /// A checkpoint in custody.
        custody_checkpoint(id: &ArtifactId) -> Option<CustodyCheckpointRow> = node_sql::get_custody_checkpoint;
        /// The checkpoints an attempt holds in custody.
        custody_checkpoints_of(attempt: &str) -> Vec<CustodyCheckpointRow> = node_sql::custody_checkpoints_of;
    }
}

/// The transaction of one hold of the node database's writer. It reads through [`NodeView`].
pub struct NodeTxn<'a> {
    view: NodeView<'a>,
    writer: &'a StoreWriter,
}

impl std::fmt::Debug for NodeTxn<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeTxn").finish_non_exhaustive()
    }
}

impl<'a> Deref for NodeTxn<'a> {
    type Target = NodeView<'a>;

    fn deref(&self) -> &NodeView<'a> {
        &self.view
    }
}

macro_rules! writes {
    ($($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $out:ty = $sql:path;)*) => {
        $(
            $(#[$meta])*
            pub fn $name(&mut self, $($arg: $ty),*) -> Result<$out> {
                self.write(stringify!($name), |c| $sql(c, $($arg),*))
            }
        )*
    };
}

impl NodeTxn<'_> {
    fn write<T>(
        &self,
        what: &'static str,
        statement: impl FnOnce(&Connection) -> SqlResult<T>,
    ) -> Result<T> {
        statement(self.view.conn).map_err(|error| {
            if backend::is_constraint(&error) {
                ConflictSnafu {
                    what: format!("{what}: {error}"),
                }
                .build()
            } else {
                self.writer.sql_error(what, error)
            }
        })
    }

    /// Sets a metadata value.
    pub fn put_metadata(&mut self, key: &str, value: &str) -> Result<()> {
        self.write("put_metadata", |c| backend::put_metadata(c, key, value))
    }

    /// Removes a metadata value.
    pub fn delete_metadata(&mut self, key: &str) -> Result<bool> {
        self.write("delete_metadata", |c| backend::delete_metadata(c, key))
    }

    /// Holds the operator drain (with what the operator gave), or ends it.
    pub fn set_operator_drain(&mut self, drain: Option<&str>) -> Result<()> {
        match drain {
            Some(value) => self.put_metadata(OPERATOR_DRAIN, value),
            None => self.delete_metadata(OPERATOR_DRAIN).map(|_| ()),
        }
    }

    /// Opens a publication intent; refused where the artifact has one.
    pub fn insert_publication_intent(&mut self, row: &PublicationIntentRow) -> Result<()> {
        self.write("insert_publication_intent", |c| {
            node_sql::insert_intent(c, row)
        })
    }

    /// Moves a publication intent from `expected_phase` to the row: false when the stored phase
    /// is another.
    pub fn swap_publication_intent(
        &mut self,
        expected_phase: &str,
        row: &PublicationIntentRow,
    ) -> Result<bool> {
        self.write("swap_publication_intent", |c| {
            node_sql::swap_intent(c, expected_phase, row)
        })
    }

    /// Writes a sandbox's first disk head: false where it has one.
    pub fn insert_rootfs_head(&mut self, row: &RootfsHeadRow) -> Result<bool> {
        self.write("insert_rootfs_head", |c| node_sql::insert_head(c, row))
    }

    /// Moves a sandbox's disk head from `expected` (execution, revision) to the row: false when
    /// the stored head is another.
    pub fn swap_rootfs_head(
        &mut self,
        expected: (&ExecutionId, u64),
        row: &RootfsHeadRow,
    ) -> Result<bool> {
        self.write("swap_rootfs_head", |c| {
            node_sql::swap_head(c, expected, row)
        })
    }

    pub(crate) fn conn(&self) -> &Connection {
        self.view.conn
    }

    pub(crate) fn writer(&self) -> &StoreWriter {
        self.writer
    }

    /// Forgets every sandbox record, as the first open of another incarnation does.
    pub(crate) fn forget_sandboxes(&mut self) -> Result<()> {
        self.write("forget every sandbox", node_sql::forget_sandboxes)
    }

    /// Forgets every file the node held, as the first open after a host reboot does.
    pub(crate) fn forget_files(&mut self, now_ms: i64) -> Result<()> {
        self.write("forget every file", |c| node_sql::forget_files(c, now_ms))
    }

    writes! {
        /// Writes an artifact.
        put_artifact(row: &ArtifactRow) -> () = node_sql::put_artifact;
        /// Removes an artifact, and its kept copy with it.
        delete_artifact(id: &ArtifactId) -> bool = node_sql::delete_artifact;
        /// Writes a template.
        put_template(row: &TemplateRow) -> () = node_sql::put_template;
        /// Removes a template.
        delete_template(name: &str) -> bool = node_sql::delete_template;
        /// Writes a node ID's tag.
        put_identity(row: &NodeIdentityRow) -> () = node_sql::put_identity;
        /// Writes an archive.
        put_archive(row: &ArchiveRow) -> () = node_sql::put_archive;
        /// Removes an archive.
        delete_archive(sandbox: &SandboxId) -> bool = node_sql::delete_archive;
        /// Writes a pending memory encode.
        put_memory_encode(row: &MemoryEncodeRow) -> () = node_sql::put_encode;
        /// Removes a pending memory encode.
        delete_memory_encode(id: &ArtifactId) -> bool = node_sql::delete_encode;
        /// Writes a kept copy; its artifact row must exist.
        put_kept_copy(row: &KeptCopyRow) -> () = node_sql::put_kept;
        /// Removes a kept copy.
        delete_kept_copy(id: &ArtifactId) -> bool = node_sql::delete_kept;
        /// Writes a failure report.
        put_failure_report(row: &FailureReportRow) -> () = node_sql::put_failure;
        /// Removes a failure report.
        delete_failure_report(id: &OperationId) -> bool = node_sql::delete_failure;
        /// Removes a publication intent.
        delete_publication_intent(id: &ArtifactId) -> bool = node_sql::delete_intent;
        /// Writes a disk cut.
        put_rootfs_cut(row: &RootfsCutRow) -> () = node_sql::put_cut;
        /// Removes a disk cut.
        delete_rootfs_cut(id: &OperationId) -> bool = node_sql::delete_cut;
        /// Removes a sandbox's disk head.
        delete_rootfs_head(sandbox: &SandboxId) -> bool = node_sql::delete_head;
        /// Records a reclamation candidate.
        put_rootfs_object(row: &RootfsObjectRow) -> () = node_sql::put_object;
        /// Removes a reclamation candidate.
        delete_rootfs_object(digest: &str) -> bool = node_sql::delete_object;
        /// Writes a mount session.
        put_mount_session(row: &MountSessionRow) -> () = node_sql::put_session;
        /// Removes a mount session.
        delete_mount_session(id: &str) -> bool = node_sql::delete_session;
        /// Writes a mount attachment.
        put_mount_attachment(row: &MountAttachmentRow) -> () = node_sql::put_attachment;
        /// Removes a mount attachment.
        delete_mount_attachment(sandbox: &SandboxId, mount: &str) -> bool = node_sql::delete_attachment;
        /// Writes a mount pin.
        put_mount_pin(row: &MountPinRow) -> () = node_sql::put_pin;
        /// Removes a mount pin.
        delete_mount_pin(sandbox: &SandboxId, mount: &str, digest: &str) -> bool = node_sql::delete_pin;
        /// Writes a replica.
        put_replica(row: &ReplicaRow) -> () = node_sql::put_replica;
        /// Removes a replica.
        delete_replica(sandbox: &SandboxId) -> bool = node_sql::delete_replica;
        /// Writes a condemnation.
        put_condemnation(row: &CondemnationRow) -> () = node_sql::put_condemnation;
        /// Removes the condemnations of `origin` up to `id`, and answers how many it held.
        delete_condemnations_through(origin: &str, id: u64) -> usize = node_sql::delete_condemnations_through;
        /// Writes a custody row.
        put_custody(row: &CustodyRow) -> () = node_sql::put_custody;
        /// Removes a custody row, and its checkpoints with it.
        delete_custody(attempt: &str) -> bool = node_sql::delete_custody;
        /// Writes a checkpoint in custody; its custody row must exist.
        put_custody_checkpoint(row: &CustodyCheckpointRow) -> () = node_sql::put_custody_checkpoint;
        /// Removes a checkpoint from custody.
        delete_custody_checkpoint(id: &ArtifactId) -> bool = node_sql::delete_custody_checkpoint;
    }
}
