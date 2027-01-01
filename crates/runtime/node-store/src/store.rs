//! The node store: its open, its searches of live rows, the write probe and the checkpoints.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{ArtifactId, RosterSequence, SandboxId};
use ahash::AHashSet;
use parking_lot::Mutex;
use rusqlite::Connection;
use snafu::{IntoError, ResultExt};

use crate::activity::{BackgroundPermit, BackgroundPermits, StartActivity};
use crate::backend::{self, DatabaseKind, WriterPragmas, shard_sql};
use crate::cache::RowCache;
use crate::checkpoint::{
    CheckpointOutcome, CheckpointSignal, CheckpointerHandle, Checkpoints, DatabaseCheckpointer,
};
use crate::config::{
    LIVE_JOURNAL_LIMIT_BYTES, NODE_JOURNAL_LIMIT_BYTES, READER_BUSY_TIMEOUT, StoreConfig,
    StoreIdentity,
};
use crate::degraded::{DegradedReason, DegradedState};
use crate::error::{IoSnafu, Result, ShardMissingSnafu, SqliteSnafu, StoreError};
use crate::layout::{
    self, Incarnation, IncarnationRead, LAYOUT, LayoutState, NODE_LAYOUT, SEQUENCE_FLOOR,
    SHARD_COUNT, SHARD_INDEX, SHARD_LAYOUT, WRITE_PROBE,
};
use crate::ledger::{Ledger, LedgerBook};
use crate::metrics::WriterUse;
use crate::node_db::NodeDatabase;
use crate::placement::shard_of;
use crate::readers::ReaderPool;
use crate::reconcile::ReconcileReport;
use crate::record::{NativeMarks, NodeState, SandboxEntry};
use crate::roster::{Observers, Roster, RowObserver};
use crate::sealing::{SealGuard, SealingSet, SealingStep};
use crate::shard::{Shard, Shared, decode_row};
use crate::writer::{StoreWriter, wal_path_of};

/// The write probe is skipped within this long of a start...
pub const PROBE_START_QUIET: Duration = Duration::from_millis(100);
/// ...unless the last probe is older than this.
pub const PROBE_MAX_AGE: Duration = Duration::from_secs(30);

/// Why the open made the shards again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShardsMade {
    /// No shard existed.
    First,
    /// The shards belonged to another instance or boot: removed unread.
    AnotherIncarnation,
    /// Shards with no incarnation file: made only in part, removed unread.
    MadeInPart,
    /// An incarnation file that does not read: its shards removed unread.
    UnreadableIncarnation,
}

/// What the open found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenReport {
    /// The count of shards the store serves.
    pub shards: usize,
    /// Why the shards were made again, where they were.
    pub shards_made: Option<ShardsMade>,
    /// The host was reset since the store was last served, or nothing says that it was not: no
    /// file the node wrote before is trusted. Another instance on the same boot is no reset.
    pub was_reset: bool,
    /// The rows held decoded.
    pub live_rows: usize,
    /// What the reconcile at open dropped.
    pub reconciled: ReconcileReport,
}

/// What the write probe did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// Every database took the probe: the store takes writes.
    Landed,
    /// Skipped: a start runs or ran within 100 ms, and the last probe is recent.
    Skipped,
    /// A database refused the probe: the store refuses writes.
    Failed(DegradedReason),
    /// A database's lock stayed held past the writer's wait: a busy database says nothing of
    /// its filesystem, so the store's state stands.
    Busy,
}

/// What a probe that did not land says of the store: nothing where it met a held lock, else the
/// reason the store refuses writes.
fn probe_verdict(error: &StoreError) -> Option<DegradedReason> {
    if let StoreError::Sqlite { error, .. } = error
        && backend::is_busy(error)
    {
        return None;
    }
    Some(error.degraded_reason().unwrap_or(DegradedReason::Io))
}

/// The checkpoints that live rows and sealing steps name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedCheckpoints {
    /// Their artifacts.
    pub artifacts: AHashSet<ArtifactId>,
    /// Their directories.
    pub directories: AHashSet<String>,
}

/// The node store: the node database, the shards, and what they share.
pub struct NodeStore {
    config: StoreConfig,
    identity: StoreIdentity,
    node: NodeDatabase,
    shards: Vec<Shard>,
    shared: Arc<Shared>,
    activity: Arc<StartActivity>,
    permits: Arc<BackgroundPermits>,
    checkpoints: Arc<Checkpoints>,
    last_probe: Mutex<Option<Instant>>,
    opened: OpenReport,
}

impl std::fmt::Debug for NodeStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeStore")
            .field("system_dir", &self.config.system_dir)
            .field("shards", &self.shards.len())
            .finish_non_exhaustive()
    }
}

fn open_writer(
    path: &Path,
    name: &str,
    kind: DatabaseKind,
    journal_size_limit: i64,
) -> Result<Connection> {
    backend::open_writer(
        path,
        WriterPragmas {
            kind,
            journal_size_limit,
            busy_timeout: READER_BUSY_TIMEOUT,
        },
    )
    .map_err(|error| {
        if backend::is_corrupt(&error) {
            layout::unreadable(path, error.to_string())
        } else {
            SqliteSnafu {
                database: name.to_owned(),
                what: "open the writer",
            }
            .into_error(error)
        }
    })
}

fn sql(name: &str, what: &'static str) -> impl FnOnce(rusqlite::Error) -> StoreError {
    let database = name.to_owned();
    move |error| SqliteSnafu { database, what }.into_error(error)
}

/// A database opened and checked, before its writer is built.
struct Opened {
    name: Arc<str>,
    path: std::path::PathBuf,
    conn: Connection,
    journal_size_limit: i64,
}

impl NodeStore {
    /// Opens the store in `config.system_dir` for `identity`, with `book` as the ledger's.
    ///
    /// The node database is opened (and made, where empty). The shards of another instance or
    /// boot, and shards made only in part, are removed unread and made again, and the node
    /// database forgets every sandbox in one transaction, and after a reset of the host every
    /// file the node held; the incarnation file is written last.
    /// A database of another layout, or one that does not open, refuses the open. Every live
    /// row is decoded and held, the roster resumes above its stored floor, the ledger is
    /// rebuilt from the rows, and the records no row stands on are dropped.
    pub fn open(
        config: StoreConfig,
        identity: StoreIdentity,
        book: Box<dyn LedgerBook>,
    ) -> Result<Self> {
        config.check()?;
        for dir in [config.system_dir.clone(), config.live_dir()] {
            std::fs::create_dir_all(&dir).context(IoSnafu {
                what: "create",
                path: dir.clone(),
            })?;
        }

        let node = Self::open_node(&config)?;

        let incarnation_path = config.incarnation_path();
        let read = layout::read_incarnation(&incarnation_path)?;
        let same_boot =
            matches!(&read, IncarnationRead::Found(found) if found.boot_id == identity.boot_id);
        let (shard_count, made) = match read {
            IncarnationRead::Found(found) if found.belongs_to(&identity) => {
                if found.shards == 0 || found.shards > 256 {
                    return Err(layout::unreadable(
                        &incarnation_path,
                        format!("an incarnation of {} shards", found.shards),
                    ));
                }
                if found.shards != config.live_shards {
                    tracing::warn!(
                        recorded = found.shards,
                        configured = config.live_shards,
                        "the shards of this incarnation keep the count they were made with"
                    );
                }
                (found.shards, None)
            }
            IncarnationRead::Found(_) => (config.live_shards, Some(ShardsMade::AnotherIncarnation)),
            IncarnationRead::Unreadable => {
                (config.live_shards, Some(ShardsMade::UnreadableIncarnation))
            }
            IncarnationRead::Missing => {
                let any = (0..256).any(|index| config.shard_path(index).exists());
                let made = if any {
                    ShardsMade::MadeInPart
                } else {
                    ShardsMade::First
                };
                (config.live_shards, Some(made))
            }
        };
        if let Some(made) = made {
            tracing::info!(?made, "the node store makes its shards");
            layout::remove_incarnation(&incarnation_path)?;
            layout::remove_shards(&config.live_dir())?;
        }

        let journal_limit = LIVE_JOURNAL_LIMIT_BYTES / shard_count as i64;
        let mut shard_dbs = Vec::with_capacity(shard_count);
        for index in 0..shard_count {
            shard_dbs.push(Self::open_shard(
                &config,
                &identity,
                index,
                shard_count,
                journal_limit,
                made.is_some(),
            )?);
        }

        let degraded = Arc::new(DegradedState::default());
        let signal = Arc::new(CheckpointSignal::default());
        let activity = Arc::new(StartActivity::default());
        let shared = Arc::new(Shared {
            cache: RowCache::default(),
            roster: Roster::resume(RosterSequence(0), RosterSequence(0)),
            ledger: Ledger::new(book),
            observers: Observers::default(),
            degraded: Arc::clone(&degraded),
            sealing: Arc::new(SealingSet::default()),
            shard_count,
        });

        let mut checkpointers = Vec::with_capacity(shard_count + 1);
        let node = Self::build_node(node, &config, &degraded, &signal, &mut checkpointers)?;
        let mut shards = Vec::with_capacity(shard_count);
        for (index, opened) in shard_dbs.into_iter().enumerate() {
            shards.push(Self::build_shard(
                index,
                opened,
                &config,
                &shared,
                &degraded,
                &signal,
                &mut checkpointers,
            )?);
        }

        let mut store = NodeStore {
            permits: Arc::new(BackgroundPermits::new(config.background_steps)),
            checkpoints: Arc::new(Checkpoints {
                databases: checkpointers,
                activity: Arc::clone(&activity),
                signal,
            }),
            config,
            identity,
            node,
            shards,
            shared,
            activity,
            last_probe: Mutex::new(None),
            opened: OpenReport {
                shards: shard_count,
                shards_made: made,
                was_reset: made.is_some() && !same_boot,
                live_rows: 0,
                reconciled: ReconcileReport::default(),
            },
        };

        if made.is_some() {
            store.node.write(WriterUse::Open, |txn| {
                txn.forget_sandboxes()?;
                if !same_boot {
                    txn.forget_files(i64::try_from(crate::unix_now_ms()).unwrap_or(i64::MAX))?;
                }
                Ok(())
            })?;
            layout::write_incarnation(
                &incarnation_path,
                &Incarnation {
                    instance: store.identity.instance,
                    boot_id: store.identity.boot_id.clone(),
                    shards: shard_count,
                },
            )?;
        }

        store.load()?;
        store.opened.live_rows = store.shared.cache.len();
        store.opened.reconciled = store.reconcile()?;
        Ok(store)
    }

    fn open_node(config: &StoreConfig) -> Result<Opened> {
        let path = config.node_path();
        let name: Arc<str> = Arc::from("node");
        let conn = open_writer(&path, &name, DatabaseKind::Node, NODE_JOURNAL_LIMIT_BYTES)?;
        let (found, populated) = backend::layout(&conn).map_err(sql(&name, "read the layout"))?;
        if layout::check(&path, found, populated, NODE_LAYOUT)? == LayoutState::Empty {
            backend::create_schema(
                &conn,
                DatabaseKind::Node,
                NODE_LAYOUT,
                &[(LAYOUT, &NODE_LAYOUT.to_string())],
            )
            .map_err(sql(&name, "make the schema"))?;
        }
        Ok(Opened {
            name,
            path,
            conn,
            journal_size_limit: NODE_JOURNAL_LIMIT_BYTES,
        })
    }

    fn open_shard(
        config: &StoreConfig,
        identity: &StoreIdentity,
        index: usize,
        count: usize,
        journal_limit: i64,
        fresh: bool,
    ) -> Result<Opened> {
        let path = config.shard_path(index);
        let name: Arc<str> = Arc::from(format!("live-{index}"));
        if !fresh && !path.exists() {
            return ShardMissingSnafu {
                incarnation: config.incarnation_path(),
                path,
            }
            .fail();
        }
        let conn = open_writer(&path, &name, DatabaseKind::Shard, journal_limit)?;
        let (found, populated) = backend::layout(&conn).map_err(sql(&name, "read the layout"))?;
        match layout::check(&path, found, populated, SHARD_LAYOUT)? {
            LayoutState::Empty if !fresh => {
                return Err(layout::unreadable(
                    &path,
                    "a shard of this incarnation is empty",
                ));
            }
            LayoutState::Empty => {
                backend::create_schema(
                    &conn,
                    DatabaseKind::Shard,
                    SHARD_LAYOUT,
                    &[
                        (LAYOUT, &SHARD_LAYOUT.to_string()),
                        (SHARD_COUNT, &count.to_string()),
                        (SHARD_INDEX, &index.to_string()),
                    ],
                )
                .map_err(sql(&name, "make the schema"))?;
                if index == 0 {
                    // The mark ledger begins with the shards, before the incarnation file.
                    let marks = NativeMarks {
                        epoch: 1,
                        boot_id: identity.boot_id.clone(),
                        high_water: 0,
                        retiring: Vec::new(),
                    };
                    shard_sql::put_marks(&conn, &marks).map_err(sql(&name, "begin the marks"))?;
                }
            }
            LayoutState::Current => {
                let recorded = |key| {
                    backend::get_metadata(&conn, key)
                        .map_err(sql(&name, "read the shard's metadata"))
                };
                let expected = [(SHARD_COUNT, count), (SHARD_INDEX, index)];
                for (key, want) in expected {
                    if recorded(key)?.as_deref() != Some(want.to_string().as_str()) {
                        return Err(layout::unreadable(
                            &path,
                            format!("its {key} is not {want}"),
                        ));
                    }
                }
            }
        }
        Ok(Opened {
            name,
            path,
            conn,
            journal_size_limit: journal_limit,
        })
    }

    fn checkpointer_of(opened: &Opened) -> Result<DatabaseCheckpointer> {
        let level = backend::synchronous(&opened.conn)
            .map_err(sql(&opened.name, "read the synchronous level"))?;
        DatabaseCheckpointer::open(
            Arc::clone(&opened.name),
            &opened.path,
            &wal_path_of(&opened.path),
            level,
            opened.journal_size_limit,
        )
    }

    fn build_node(
        opened: Opened,
        config: &StoreConfig,
        degraded: &Arc<DegradedState>,
        signal: &Arc<CheckpointSignal>,
        checkpointers: &mut Vec<DatabaseCheckpointer>,
    ) -> Result<NodeDatabase> {
        let readers = ReaderPool::open(
            Arc::clone(&opened.name),
            &opened.path,
            DatabaseKind::Node,
            config.node_readers,
            Arc::clone(degraded),
        )?;
        checkpointers.push(Self::checkpointer_of(&opened)?);
        let writer = StoreWriter::new(
            Arc::clone(&opened.name),
            DatabaseKind::Node,
            opened.conn,
            Arc::clone(degraded),
            Arc::clone(signal),
        );
        Ok(NodeDatabase::new(
            opened.name,
            &opened.path,
            writer,
            readers,
        ))
    }

    fn build_shard(
        index: usize,
        opened: Opened,
        config: &StoreConfig,
        shared: &Arc<Shared>,
        degraded: &Arc<DegradedState>,
        signal: &Arc<CheckpointSignal>,
        checkpointers: &mut Vec<DatabaseCheckpointer>,
    ) -> Result<Shard> {
        let readers = ReaderPool::open(
            Arc::clone(&opened.name),
            &opened.path,
            DatabaseKind::Shard,
            config.live_readers,
            Arc::clone(degraded),
        )?;
        checkpointers.push(Self::checkpointer_of(&opened)?);
        let writer = StoreWriter::new(
            Arc::clone(&opened.name),
            DatabaseKind::Shard,
            opened.conn,
            Arc::clone(degraded),
            Arc::clone(signal),
        );
        Ok(Shard::new(
            index,
            opened.name,
            &opened.path,
            writer,
            readers,
            Arc::clone(shared),
        ))
    }

    /// Decodes and holds every live row, resumes the roster and rebuilds the ledger.
    fn load(&mut self) -> Result<()> {
        let node_floor = self
            .node
            .read(|view| view.metadata(SEQUENCE_FLOOR))?
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or(0);
        let mut floor = node_floor;
        let mut published = 0u64;
        let count = self.shards.len();
        for shard in &self.shards {
            let index = shard.index();
            let (stored, shard_floor) = shard.readers().read("load the live rows", |conn| {
                Ok((
                    shard_sql::live_rows(conn)?,
                    backend::get_metadata(conn, SEQUENCE_FLOOR)?,
                ))
            })?;
            if let Some(value) = shard_floor.and_then(|text| text.parse::<u64>().ok()) {
                floor = floor.max(value);
            }
            for row in stored {
                let entry = decode_row(row)?;
                if shard_of(&entry.sandbox_id, count) != index {
                    return Err(layout::unreadable(
                        shard.path(),
                        format!("it holds {}, a row of another shard", entry.sandbox_id),
                    ));
                }
                if let Some(seq) = entry.seq {
                    published = published.max(seq.0);
                }
                let entry = Arc::new(entry);
                self.shared.cache.apply(&entry.sandbox_id, Some(&entry));
            }
        }
        // The node database keeps the floor across a reboot that removes the shards.
        if floor > node_floor {
            let text = floor.to_string();
            self.node.write(WriterUse::Open, |txn| {
                txn.put_metadata(SEQUENCE_FLOOR, &text)
            })?;
        }
        self.shared
            .roster
            .reset(RosterSequence(floor), RosterSequence(published));
        self.shared.ledger.rebuild(&self.shared.cache.snapshot());
        Ok(())
    }

    /// What the open found.
    pub fn open_report(&self) -> &OpenReport {
        &self.opened
    }

    /// The configuration the store opened with.
    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    /// The incarnation the store serves.
    pub fn identity(&self) -> &StoreIdentity {
        &self.identity
    }

    /// The node database.
    pub fn node(&self) -> &NodeDatabase {
        &self.node
    }

    /// The count of shards.
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    /// Every shard.
    pub fn shards(&self) -> &[Shard] {
        &self.shards
    }

    /// The shard that holds `sandbox`.
    pub fn shard_for(&self, sandbox: &SandboxId) -> &Shard {
        let index = shard_of(sandbox, self.shards.len());
        // `shard_of` is below the count, which is at least 1.
        &self.shards[index.min(self.shards.len() - 1)]
    }

    /// The ledger beside the writers.
    pub fn ledger(&self) -> &Ledger {
        &self.shared.ledger
    }

    /// Adds an observer of every committed change of a row.
    pub fn observe(&self, observer: Arc<dyn RowObserver>) {
        self.shared.observers.add(observer);
    }

    /// The roster's cursor: every minted stamp at or below it is published.
    pub fn roster_cursor(&self) -> RosterSequence {
        self.shared.roster.cursor()
    }

    /// The running creates and restores the background work yields to.
    pub fn activity(&self) -> &Arc<StartActivity> {
        &self.activity
    }

    /// Waits for a permit of the background steps, in the order asked.
    pub fn background_permit(&self) -> BackgroundPermit {
        self.permits.acquire()
    }

    /// The background step permits.
    pub fn background_permits(&self) -> &Arc<BackgroundPermits> {
        &self.permits
    }

    /// Registers a step between its two commits. Register before the node database commit and
    /// drop the guard after the shard commit.
    pub fn begin_sealing(&self, step: SealingStep) -> SealGuard {
        self.shared.sealing.begin(step)
    }

    /// Has the store refuse writes as one on a full disk does, or take them again. A write probe
    /// that lands has it take them too.
    #[cfg(feature = "test-support")]
    pub fn refuse_writes(&self, refuse: bool) {
        if refuse {
            self.shared.degraded.degrade(DegradedReason::Full);
        } else {
            self.shared.degraded.clear();
        }
    }

    /// Why the store refuses writes, if it does.
    pub fn degraded(&self) -> Option<DegradedReason> {
        self.shared.degraded.reason()
    }

    /// The live row of a sandbox, as the store holds it decoded.
    pub fn row(&self, sandbox: &SandboxId) -> Option<Arc<SandboxEntry>> {
        self.shared.cache.get(sandbox)
    }

    /// The row of a sandbox, ended rows included (an ended row is read on a reader).
    pub fn row_any(&self, sandbox: &SandboxId) -> Result<Option<Arc<SandboxEntry>>> {
        if let Some(entry) = self.shared.cache.get(sandbox) {
            return Ok(Some(entry));
        }
        Ok(self
            .shard_for(sandbox)
            .read(|view| view.row(sandbox))?
            .map(Arc::new))
    }

    /// Every live row.
    pub fn live_rows(&self) -> Vec<Arc<SandboxEntry>> {
        self.shared.cache.snapshot()
    }

    /// The count of live rows.
    pub fn live_count(&self) -> usize {
        self.shared.cache.len()
    }

    /// The live rows of each state.
    pub fn state_counts(&self) -> BTreeMap<NodeState, usize> {
        let mut counts = BTreeMap::new();
        self.shared
            .cache
            .for_each(|entry| *counts.entry(entry.state).or_default() += 1);
        counts
    }

    /// The live rows past their running deadline at `now_ms`, in a state the deadline applies
    /// to.
    pub fn expired(&self, now_ms: i64) -> Vec<Arc<SandboxEntry>> {
        let mut rows = Vec::new();
        self.shared.cache.for_each(|entry| {
            if entry.state.has_deadline() && entry.record.deadline_ms <= now_ms {
                rows.push(Arc::clone(entry));
            }
        });
        rows
    }

    /// Up to `limit` ended runs that the control plane is to be told of by `now_ms`, longest due
    /// first.
    pub fn owed_ends(&self, now_ms: i64, limit: usize) -> Result<Vec<SandboxId>> {
        let mut owed = Vec::new();
        for shard in self.shards() {
            owed.extend(shard.readers().read("look for owed ends", |conn| {
                shard_sql::owed_ends(conn, now_ms, limit)
            })?);
        }
        owed.sort_unstable_by_key(|(due, _)| *due);
        owed.truncate(limit);
        Ok(owed.into_iter().map(|(_, sandbox)| sandbox).collect())
    }

    /// The checkpoints that sealing steps and live rows name. The sealing steps are read before
    /// the rows, so a step between its two commits is never missed.
    pub fn named_checkpoints(&self) -> NamedCheckpoints {
        let mut named = NamedCheckpoints::default();
        for step in self.shared.sealing.snapshot() {
            named.artifacts.insert(step.artifact_id);
            named.directories.insert(step.directory);
        }
        self.shared.cache.for_each(|entry| {
            if let Some(snapshot) = &entry.record.snapshot {
                named.artifacts.insert(snapshot.artifact_id);
                named.directories.insert(snapshot.directory.clone());
            }
        });
        named
    }

    /// The write probe of the lifecycle sweep: a write of every database. It is skipped while a
    /// start runs or within 100 ms of the last one, unless the last probe is more than 30 s
    /// old, and never skipped while the store refuses writes. A probe that meets a held lock
    /// changes nothing. A probe that lands clears a
    /// degraded store; one that fails degrades it.
    pub fn write_probe(&self, now_ms: i64) -> ProbeOutcome {
        let degraded = self.shared.degraded.reason();
        if degraded == Some(DegradedReason::Corrupt) {
            return ProbeOutcome::Failed(DegradedReason::Corrupt);
        }
        let now = Instant::now();
        {
            let mut last = self.last_probe.lock();
            let recent = last.is_some_and(|at| now.saturating_duration_since(at) < PROBE_MAX_AGE);
            if degraded.is_none() && recent && !self.activity.quiet_for(PROBE_START_QUIET, now) {
                return ProbeOutcome::Skipped;
            }
            *last = Some(now);
        }
        let value = now_ms.to_string();
        let writers =
            std::iter::once(self.node.writer()).chain(self.shards.iter().map(Shard::writer));
        for writer in writers {
            let landed = writer
                .hold_for_write(WriterUse::Probe)
                .and_then(|mut hold| {
                    hold.transaction(|conn| {
                        backend::put_metadata(conn, WRITE_PROBE, &value)
                            .map_err(|error| writer.sql_error("land the write probe", error))
                    })
                });
            if let Err(error) = landed {
                let Some(reason) = probe_verdict(&error) else {
                    tracing::warn!(database = writer.name(), %error, "the write probe met a held lock");
                    return ProbeOutcome::Busy;
                };
                self.shared.degraded.degrade(reason);
                tracing::warn!(database = writer.name(), %error, "the write probe failed");
                return ProbeOutcome::Failed(reason);
            }
        }
        self.shared.degraded.clear();
        ProbeOutcome::Landed
    }

    /// One checkpoint pass over every database.
    pub fn checkpoint_pass(&self) -> Result<Vec<CheckpointOutcome>> {
        self.checkpoints.pass()
    }

    /// Starts the thread of the checkpoint passes: every 5 s and at a writer's wake.
    pub fn spawn_checkpointer(&self) -> Result<CheckpointerHandle> {
        CheckpointerHandle::spawn(Arc::clone(&self.checkpoints))
    }

    /// The `synchronous` level of each database's checkpoint connection, by database.
    pub fn checkpoint_synchronous(&self) -> Result<Vec<(String, i64)>> {
        self.checkpoints
            .databases
            .iter()
            .map(|database| {
                database
                    .synchronous()
                    .map(|level| (database.name().to_owned(), level))
            })
            .collect()
    }

    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
