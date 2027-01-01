//! A sandbox shard: its writer, its readers, and the transaction a step writes in.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::{OperationId, RosterSequence, SandboxId};
use ahash::AHashMap;
use rusqlite::Connection;
use snafu::IntoError;

use crate::backend::shard_sql::{self, OperationColumns, RowColumns, StoredOperation, StoredRow};
use crate::backend::{self, SqlResult};
use crate::body::{BodyCodec, ShardBody};
use crate::cache::RowCache;
use crate::degraded::DegradedState;
use crate::error::{ConflictSnafu, IdempotencyConflictSnafu, Result, SqliteSnafu, StoreError};
use crate::ledger::{Ledger, LedgerBook};
use crate::metrics::WriterUse;
use crate::placement::shard_of;
use crate::readers::ReaderPool;
use crate::record::{
    CancelRecord, NativeAdmission, NativeMarks, NetworkResource, OperationDraft, OperationEntry,
    RestoreAttempt, RestoreRefusal, RowDraft, SandboxEntry,
};
use crate::roster::{Observers, Roster, RowChange};
use crate::sealing::SealingSet;
use crate::writer::StoreWriter;

/// The table name a sandbox body reports in its errors.
pub(crate) const SANDBOXES: &str = "sandboxes";
/// The table name an operation body reports in its errors.
pub(crate) const OPERATIONS: &str = "operations";

/// What every shard shares with the store.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) cache: RowCache,
    pub(crate) roster: Roster,
    pub(crate) ledger: Ledger,
    pub(crate) observers: Observers,
    pub(crate) degraded: Arc<DegradedState>,
    pub(crate) sealing: Arc<SealingSet>,
    pub(crate) shard_count: usize,
}

/// A row whose body is encoded, before any writer is taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRow {
    draft: RowDraft,
    body: ShardBody,
}

impl PreparedRow {
    /// Encodes the row's body.
    pub fn new(draft: RowDraft) -> Result<Self> {
        let body = BodyCodec::shard(SANDBOXES, &draft.record)?;
        Ok(PreparedRow { draft, body })
    }

    /// The row.
    pub fn draft(&self) -> &RowDraft {
        &self.draft
    }

    /// The encoded body.
    pub fn body(&self) -> &ShardBody {
        &self.body
    }
}

/// An operation whose body is encoded, before any writer is taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedOperation {
    draft: OperationDraft,
    body: ShardBody,
}

impl PreparedOperation {
    /// Encodes the operation's body.
    pub fn new(draft: OperationDraft) -> Result<Self> {
        let body = BodyCodec::shard(OPERATIONS, &draft.record)?;
        Ok(PreparedOperation { draft, body })
    }

    /// The operation.
    pub fn draft(&self) -> &OperationDraft {
        &self.draft
    }
}

/// What beginning an operation found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Begun {
    /// The operation is new and now journaled.
    Started(OperationEntry),
    /// The operation was journaled with the same digest: a replay answers from this record.
    Replay(OperationEntry),
}

impl Begun {
    /// The journaled record.
    pub fn entry(&self) -> &OperationEntry {
        match self {
            Begun::Started(entry) | Begun::Replay(entry) => entry,
        }
    }

    /// Whether this is a replay.
    pub fn is_replay(&self) -> bool {
        matches!(self, Begun::Replay(_))
    }
}

#[derive(Debug)]
struct PendingRow {
    after: Option<Arc<SandboxEntry>>,
}

#[derive(Debug, Default)]
struct Pending {
    rows: AHashMap<SandboxId, PendingRow>,
    order: Vec<SandboxId>,
    minted: Vec<RosterSequence>,
    floor: Option<RosterSequence>,
}

/// A sandbox shard.
pub struct Shard {
    index: usize,
    name: Arc<str>,
    path: PathBuf,
    writer: StoreWriter,
    readers: ReaderPool,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Shard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shard")
            .field("index", &self.index)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Shard {
    pub(crate) fn new(
        index: usize,
        name: Arc<str>,
        path: &Path,
        writer: StoreWriter,
        readers: ReaderPool,
        shared: Arc<Shared>,
    ) -> Self {
        Shard {
            index,
            name,
            path: path.to_path_buf(),
            writer,
            readers,
            shared,
        }
    }

    /// The shard's index.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The shard's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The shard's writer.
    pub fn writer(&self) -> &StoreWriter {
        &self.writer
    }

    /// Runs `body` in one transaction under the shard's writer, held for `use_`. After the
    /// commit, still under the writer, the store installs every row the transaction wrote in
    /// the rows it holds decoded, hands each change to the ledger and the observers in commit
    /// order, and publishes the stamps. A failure leaves nothing.
    pub fn write<R>(
        &self,
        use_: WriterUse,
        body: impl FnOnce(&mut ShardTxn<'_>) -> Result<R>,
    ) -> Result<R> {
        let mut hold = self.writer.hold_for_write(use_)?;
        let mut pending = Pending::default();
        let outcome = hold.transaction(|conn| {
            let mut txn = ShardTxn {
                shard: self,
                conn,
                now_ms: crate::unix_now_ms(),
                pending: &mut pending,
            };
            body(&mut txn)
        });
        let roster = &self.shared.roster;
        match outcome {
            Ok(value) => {
                if let Some(floor) = pending.floor {
                    roster.floor_landed(floor);
                }
                let mut changes = Vec::with_capacity(pending.order.len());
                for sandbox in pending.order {
                    let Some(row) = pending.rows.remove(&sandbox) else {
                        continue;
                    };
                    let before = self.shared.cache.apply(&sandbox, row.after.as_ref());
                    changes.push(RowChange {
                        shard: self.index,
                        sandbox_id: sandbox,
                        before,
                        after: row.after,
                    });
                }
                self.shared.ledger.committed(&changes);
                self.shared.observers.notify(&changes);
                roster.settle(&pending.minted);
                Ok(value)
            }
            Err(error) => {
                roster.settle(&pending.minted);
                Err(error)
            }
        }
    }

    /// Runs `body` over one snapshot of the shard, on a reader.
    pub fn read<R>(&self, body: impl FnOnce(&ShardView<'_>) -> Result<R>) -> Result<R> {
        self.readers.snapshot(|conn| {
            body(&ShardView {
                conn,
                name: &self.name,
            })
        })
    }

    /// The shard's operation journal, read on a reader.
    pub fn journal(&self) -> OperationJournal<'_> {
        OperationJournal { shard: self }
    }

    pub(crate) fn readers(&self) -> &ReaderPool {
        &self.readers
    }

    fn check_placement(&self, sandbox: &SandboxId) -> Result<()> {
        let home = shard_of(sandbox, self.shared.shard_count);
        if home != self.index {
            return ConflictSnafu {
                what: format!(
                    "sandbox {sandbox} belongs to shard {home}, not shard {}",
                    self.index
                ),
            }
            .fail();
        }
        Ok(())
    }
}

/// The operation journal of a shard: the reads of its operations on a reader. A journal write
/// is part of a step's transaction ([`ShardTxn::begin_operation`]).
#[derive(Debug)]
pub struct OperationJournal<'a> {
    shard: &'a Shard,
}

impl OperationJournal<'_> {
    /// An operation by its ID.
    pub fn get(&self, operation: &OperationId) -> Result<Option<OperationEntry>> {
        self.shard.read(|view| view.operation(operation))
    }

    /// Every operation still in flight.
    pub fn in_flight(&self) -> Result<Vec<OperationEntry>> {
        self.shard.read(|view| view.operations_in_flight())
    }

    /// The attempts of a client's request operation.
    pub fn by_request(&self, request: &OperationId) -> Result<Vec<OperationEntry>> {
        self.shard.read(|view| view.operations_by_request(request))
    }
}

pub(crate) fn decode_row(stored: StoredRow) -> Result<SandboxEntry> {
    let record = BodyCodec::Shard.decode(SANDBOXES, &stored.body)?;
    Ok(SandboxEntry {
        sandbox_id: stored.sandbox_id,
        placement_operation_id: stored.placement_operation_id,
        take_operation_id: stored.take_operation_id,
        state: stored.state,
        updated_at_ms: stored.updated_at_ms,
        seq: stored.seq,
        record,
    })
}

pub(crate) fn decode_operation(stored: StoredOperation) -> Result<OperationEntry> {
    let record = BodyCodec::Shard.decode(OPERATIONS, &stored.body)?;
    Ok(OperationEntry {
        operation_id: stored.operation_id,
        request_operation_id: stored.request_operation_id,
        completed_at_ms: stored.completed_at_ms,
        seq: stored.seq,
        record,
    })
}

fn sql(name: &str, what: &'static str) -> impl FnOnce(rusqlite::Error) -> StoreError {
    let database = name.to_owned();
    move |error| SqliteSnafu { database, what }.into_error(error)
}

/// The reads of a shard's tables over one connection: a reader's snapshot, or a step's
/// transaction.
#[derive(Debug)]
pub struct ShardView<'a> {
    conn: &'a Connection,
    name: &'a str,
}

impl ShardView<'_> {
    fn run<T>(
        &self,
        what: &'static str,
        read: impl FnOnce(&Connection) -> SqlResult<T>,
    ) -> Result<T> {
        read(self.conn).map_err(sql(self.name, what))
    }

    /// A sandbox row as the table holds it, ended rows included.
    pub fn row(&self, sandbox: &SandboxId) -> Result<Option<SandboxEntry>> {
        self.run("read a row", |c| shard_sql::get_row(c, sandbox))?
            .map(decode_row)
            .transpose()
    }

    /// The row a create's placement operation made.
    pub fn row_by_placement(&self, operation: &OperationId) -> Result<Option<SandboxEntry>> {
        self.run("read a row by its placement", |c| {
            shard_sql::row_by_placement(c, operation)
        })?
        .map(decode_row)
        .transpose()
    }

    /// The row a take's operation took.
    pub fn row_by_take(&self, operation: &OperationId) -> Result<Option<SandboxEntry>> {
        self.run("read a row by its take", |c| {
            shard_sql::row_by_take(c, operation)
        })?
        .map(decode_row)
        .transpose()
    }

    /// The count of rows the table holds, ended rows included.
    pub fn row_count(&self) -> Result<u64> {
        let count = self.run("count the rows", shard_sql::count_rows)?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// An operation by its ID.
    pub fn operation(&self, operation: &OperationId) -> Result<Option<OperationEntry>> {
        self.run("read an operation", |c| {
            shard_sql::get_operation(c, operation)
        })?
        .map(decode_operation)
        .transpose()
    }

    /// Every operation still in flight.
    pub fn operations_in_flight(&self) -> Result<Vec<OperationEntry>> {
        self.run(
            "read the operations in flight",
            shard_sql::operations_in_flight,
        )?
        .into_iter()
        .map(decode_operation)
        .collect()
    }

    /// The attempts of a client's request operation.
    pub fn operations_by_request(&self, request: &OperationId) -> Result<Vec<OperationEntry>> {
        self.run("read the attempts of a request", |c| {
            shard_sql::operations_by_request(c, request)
        })?
        .into_iter()
        .map(decode_operation)
        .collect()
    }

    /// The restore refusal of a sandbox.
    pub fn restore_refusal(&self, sandbox: &SandboxId) -> Result<Option<RestoreRefusal>> {
        self.run("read a restore refusal", |c| {
            shard_sql::get_restore_refusal(c, sandbox)
        })
    }

    /// The restore attempt of a sandbox.
    pub fn restore_attempt(&self, sandbox: &SandboxId) -> Result<Option<RestoreAttempt>> {
        self.run("read a restore attempt", |c| {
            shard_sql::get_restore_attempt(c, sandbox)
        })
    }

    /// Whether a restore attempt of the shard is under way.
    pub fn any_open_restore_attempt(&self) -> Result<bool> {
        self.run(
            "look for restore attempts",
            shard_sql::any_open_restore_attempt,
        )
    }

    /// The cancel record of a sandbox.
    pub fn cancellation(&self, sandbox: &SandboxId) -> Result<Option<CancelRecord>> {
        self.run("read a cancellation", |c| {
            shard_sql::get_cancellation(c, sandbox)
        })
    }

    /// The cancel record that names a placement operation.
    pub fn cancellation_by_placement(
        &self,
        operation: &OperationId,
    ) -> Result<Option<CancelRecord>> {
        self.run("read a cancellation by its placement", |c| {
            shard_sql::cancellation_by_placement(c, operation)
        })
    }

    /// The network journal entry of a sandbox.
    pub fn network(&self, sandbox: &SandboxId) -> Result<Option<NetworkResource>> {
        self.run("read a network entry", |c| {
            shard_sql::get_network(c, sandbox)
        })
    }

    /// Every network journal entry.
    pub fn networks(&self) -> Result<Vec<NetworkResource>> {
        self.run("read the network journal", shard_sql::all_networks)
    }

    /// The native admission of a sandbox.
    pub fn admission(&self, sandbox: &SandboxId) -> Result<Option<NativeAdmission>> {
        self.run("read an admission", |c| {
            shard_sql::get_admission(c, sandbox)
        })
    }

    /// Every native admission.
    pub fn admissions(&self) -> Result<Vec<NativeAdmission>> {
        self.run("read the admissions", shard_sql::all_admissions)
    }

    /// The mark epoch (shard 0 only).
    pub fn marks(&self) -> Result<Option<NativeMarks>> {
        self.run("read the mark epoch", shard_sql::get_marks)
    }

    /// A metadata value.
    pub fn metadata(&self, key: &str) -> Result<Option<String>> {
        self.run("read metadata", |c| backend::get_metadata(c, key))
    }
}

/// The transaction of one hold of a shard's writer.
pub struct ShardTxn<'a> {
    shard: &'a Shard,
    conn: &'a Connection,
    now_ms: u64,
    pending: &'a mut Pending,
}

impl std::fmt::Debug for ShardTxn<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShardTxn")
            .field("shard", &self.shard.index)
            .finish_non_exhaustive()
    }
}

impl ShardTxn<'_> {
    /// The shard's index.
    pub fn index(&self) -> usize {
        self.shard.index
    }

    /// The reads of the shard's tables inside this transaction.
    pub fn view(&self) -> ShardView<'_> {
        ShardView {
            conn: self.conn,
            name: &self.shard.name,
        }
    }

    fn run<T>(
        &self,
        what: &'static str,
        statement: impl FnOnce(&Connection) -> SqlResult<T>,
    ) -> Result<T> {
        statement(self.conn).map_err(|error| {
            if backend::is_constraint(&error) {
                ConflictSnafu {
                    what: format!("cannot {what}: {error}"),
                }
                .build()
            } else {
                self.shard.writer.sql_error(what, error)
            }
        })
    }

    /// The row as this transaction sees it, if it has not ended: what it wrote, or the row the
    /// store holds decoded.
    pub fn live_row(&self, sandbox: &SandboxId) -> Option<Arc<SandboxEntry>> {
        match self.pending.rows.get(sandbox) {
            Some(pending) => pending
                .after
                .as_ref()
                .filter(|entry| !entry.state.is_ended())
                .cloned(),
            None => self.shard.shared.cache.get(sandbox),
        }
    }

    /// The row as this transaction sees it, ended rows included.
    pub fn row(&self, sandbox: &SandboxId) -> Result<Option<Arc<SandboxEntry>>> {
        if let Some(pending) = self.pending.rows.get(sandbox) {
            return Ok(pending.after.clone());
        }
        if let Some(held) = self.shard.shared.cache.get(sandbox) {
            return Ok(Some(held));
        }
        Ok(self.view().row(sandbox)?.map(Arc::new))
    }

    /// The row a create's placement operation made, ended rows included.
    pub fn row_by_placement(&self, operation: &OperationId) -> Result<Option<Arc<SandboxEntry>>> {
        match self.view().row_by_placement(operation)? {
            Some(stored) => self.row(&stored.sandbox_id),
            None => Ok(self
                .pending
                .rows
                .values()
                .filter_map(|pending| pending.after.as_ref())
                .find(|entry| entry.placement_operation_id.as_ref() == Some(operation))
                .cloned()),
        }
    }

    /// The row a take's operation took, ended rows included.
    pub fn row_by_take(&self, operation: &OperationId) -> Result<Option<Arc<SandboxEntry>>> {
        match self.view().row_by_take(operation)? {
            Some(stored) => self.row(&stored.sandbox_id),
            None => Ok(self
                .pending
                .rows
                .values()
                .filter_map(|pending| pending.after.as_ref())
                .find(|entry| entry.take_operation_id.as_ref() == Some(operation))
                .cloned()),
        }
    }

    fn mint(&mut self) -> Result<RosterSequence> {
        let minted = self.shard.shared.roster.mint(self.now_ms)?;
        self.pending.minted.push(minted.seq);
        if let Some(floor) = minted.floor
            && self.pending.floor < Some(floor)
        {
            let text = floor.0.to_string();
            self.run("store the sequence floor", |c| {
                backend::put_metadata(c, crate::layout::SEQUENCE_FLOOR, &text)
            })?;
            self.pending.floor = Some(floor);
        }
        Ok(minted.seq)
    }

    /// Writes a sandbox row with a new roster stamp.
    ///
    /// A step never erases a memory chain: where the row the store holds names the same
    /// checkpoint with a memory chain and this row's chain is empty, the held chain is copied
    /// into this row, and only then is its body encoded again.
    pub fn put_row(&mut self, row: PreparedRow) -> Result<Arc<SandboxEntry>> {
        let PreparedRow {
            mut draft,
            mut body,
        } = row;
        self.shard.check_placement(&draft.sandbox_id)?;
        let held = self.live_row(&draft.sandbox_id);
        if let Some(held) = &held
            && let (Some(held_snapshot), Some(snapshot)) = (
                held.record.snapshot.as_ref(),
                draft.record.snapshot.as_mut(),
            )
            && held_snapshot.artifact_id == snapshot.artifact_id
            && snapshot.memory_chain.is_none()
            && held_snapshot.memory_chain.is_some()
        {
            snapshot.memory_chain = held_snapshot.memory_chain.clone();
            body = BodyCodec::shard(SANDBOXES, &draft.record)?;
        }
        let seq = self.mint()?;
        let columns = RowColumns {
            sandbox_id: &draft.sandbox_id,
            placement_operation_id: draft.placement_operation_id.as_ref(),
            take_operation_id: draft.take_operation_id.as_ref(),
            state: draft.state,
            updated_at_ms: draft.updated_at_ms,
            seq: Some(seq),
            owed_at_ms: draft.record.end_owed.as_ref().map(|owed| owed.due_ms),
            body: body.as_bytes(),
        };
        let steps = held.is_some_and(|held| {
            held.placement_operation_id == draft.placement_operation_id
                && held.take_operation_id == draft.take_operation_id
        });
        if !steps {
            self.run("write a row", |c| shard_sql::put_row(c, &columns))?;
        } else if !self.run("write a row's step", |c| shard_sql::step_row(c, &columns))? {
            return ConflictSnafu {
                what: format!("the row of {} is held and not stored", draft.sandbox_id),
            }
            .fail();
        }
        let sandbox = draft.sandbox_id;
        let entry = Arc::new(draft.into_entry(Some(seq)));
        self.record_change(sandbox, Some(Arc::clone(&entry)));
        Ok(entry)
    }

    /// Removes a sandbox row.
    pub fn delete_row(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.shard.check_placement(sandbox)?;
        let removed = self.run("remove a row", |c| shard_sql::delete_row(c, sandbox))?;
        if removed {
            self.record_change(*sandbox, None);
        }
        Ok(removed)
    }

    fn record_change(&mut self, sandbox: SandboxId, after: Option<Arc<SandboxEntry>>) {
        match self.pending.rows.get_mut(&sandbox) {
            Some(pending) => pending.after = after,
            None => {
                self.pending.order.push(sandbox);
                self.pending.rows.insert(sandbox, PendingRow { after });
            }
        }
    }

    /// An operation by its ID, inside this transaction.
    pub fn operation(&self, operation: &OperationId) -> Result<Option<OperationEntry>> {
        self.view().operation(operation)
    }

    /// Journals a new operation, before its first side effect. An operation already journaled
    /// with the same digest is a replay and answers its record; with another digest it is
    /// refused `idempotency_conflict`.
    pub fn begin_operation(&mut self, operation: PreparedOperation) -> Result<Begun> {
        let draft = operation.draft();
        if let Some(existing) = self.operation(&draft.operation_id)? {
            if existing.record.digest == draft.record.digest
                && existing.record.sandbox_id == draft.record.sandbox_id
                && existing.record.kind == draft.record.kind
            {
                return Ok(Begun::Replay(existing));
            }
            return IdempotencyConflictSnafu {
                operation: draft.operation_id,
            }
            .fail();
        }
        self.put_operation(operation).map(Begun::Started)
    }

    /// Writes an operation. Its roster sequence is the stamp of the row its disposition
    /// carries: the sandbox's row as this transaction sees it.
    pub fn put_operation(&mut self, operation: PreparedOperation) -> Result<OperationEntry> {
        let PreparedOperation { draft, body } = operation;
        self.shard.check_placement(&draft.record.sandbox_id)?;
        let seq = self
            .row(&draft.record.sandbox_id)?
            .and_then(|entry| entry.seq);
        let columns = OperationColumns {
            operation_id: &draft.operation_id,
            request_operation_id: draft.request_operation_id.as_ref(),
            completed_at_ms: draft.completed_at_ms,
            seq,
            body: body.as_bytes(),
        };
        // The first write of an operation, and the one that completes it, move its index entries.
        self.run("write an operation", |c| {
            if !shard_sql::step_operation(c, &columns)? {
                shard_sql::put_operation(c, &columns)?;
            }
            Ok(())
        })?;
        Ok(draft.into_entry(seq))
    }

    /// Removes an operation.
    pub fn delete_operation(&mut self, operation: &OperationId) -> Result<bool> {
        self.run("remove an operation", |c| {
            shard_sql::delete_operation(c, operation)
        })
    }

    /// Records a restore refusal.
    pub fn put_restore_refusal(&mut self, refusal: &RestoreRefusal) -> Result<()> {
        self.shard.check_placement(&refusal.sandbox_id)?;
        self.run("write a restore refusal", |c| {
            shard_sql::put_restore_refusal(c, refusal)
        })
    }

    /// Removes a restore refusal.
    pub fn delete_restore_refusal(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.run("remove a restore refusal", |c| {
            shard_sql::delete_restore_refusal(c, sandbox)
        })
    }

    /// Records a restore attempt.
    pub fn put_restore_attempt(&mut self, attempt: &RestoreAttempt) -> Result<()> {
        self.shard.check_placement(&attempt.sandbox_id)?;
        self.run("write a restore attempt", |c| {
            shard_sql::put_restore_attempt(c, attempt)
        })
    }

    /// Removes a restore attempt.
    pub fn delete_restore_attempt(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.run("remove a restore attempt", |c| {
            shard_sql::delete_restore_attempt(c, sandbox)
        })
    }

    /// Records `failure` for every restore attempt of the shard under way; answers how many.
    pub fn fail_open_restore_attempts(&mut self, failure: &str) -> Result<usize> {
        self.run("end the restore attempts under way", |c| {
            shard_sql::fail_open_restore_attempts(c, failure)
        })
    }

    /// Records a create cancellation.
    pub fn put_cancellation(&mut self, cancel: &CancelRecord) -> Result<()> {
        self.shard.check_placement(&cancel.sandbox_id)?;
        self.run("write a cancellation", |c| {
            shard_sql::put_cancellation(c, cancel)
        })
    }

    /// Removes a create cancellation.
    pub fn delete_cancellation(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.run("remove a cancellation", |c| {
            shard_sql::delete_cancellation(c, sandbox)
        })
    }

    /// Journals a native network slot.
    pub fn put_network(&mut self, network: &NetworkResource) -> Result<()> {
        self.shard.check_placement(&network.sandbox_id)?;
        self.run("write a network entry", |c| {
            shard_sql::put_network(c, network)
        })
    }

    /// Removes a native network slot from the journal.
    pub fn delete_network(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.run("remove a network entry", |c| {
            shard_sql::delete_network(c, sandbox)
        })
    }

    /// Records a native admission.
    pub fn put_admission(&mut self, admission: &NativeAdmission) -> Result<()> {
        self.shard.check_placement(&admission.sandbox_id)?;
        self.run("write an admission", |c| {
            shard_sql::put_admission(c, admission)
        })
    }

    /// Removes a native admission.
    pub fn delete_admission(&mut self, sandbox: &SandboxId) -> Result<bool> {
        self.run("remove an admission", |c| {
            shard_sql::delete_admission(c, sandbox)
        })
    }

    /// Writes the mark epoch (shard 0 only).
    pub fn put_marks(&mut self, marks: &NativeMarks) -> Result<()> {
        if self.shard.index != 0 {
            return ConflictSnafu {
                what: "the mark epoch lives in shard 0",
            }
            .fail();
        }
        self.run("write the mark epoch", |c| shard_sql::put_marks(c, marks))
    }

    /// Runs `f` on the ledger's book. The ledger is taken after this writer and released
    /// before the next statement.
    pub fn ledger<R>(&self, f: impl FnOnce(&mut dyn LedgerBook) -> R) -> R {
        self.shard.shared.ledger.with(f)
    }

    pub(crate) fn conn(&self) -> &Connection {
        self.conn
    }

    pub(crate) fn writer(&self) -> &StoreWriter {
        &self.shard.writer
    }
}
