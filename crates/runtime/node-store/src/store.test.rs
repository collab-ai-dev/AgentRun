use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{ArtifactId, InstanceId, OperationId, SandboxId, Uuid};
use parking_lot::Mutex;

use super::{NodeStore, ProbeOutcome, ShardsMade};
use crate::backend;
use crate::body::BodyCodec;
use crate::checkpoint::Truncate;
use crate::config::{StoreConfig, StoreIdentity};
use crate::degraded::DegradedReason;
use crate::error::StoreError;
use crate::examples::{self, Draw};
use crate::ledger::RowCountBook;
use crate::metrics::WriterUse;
use crate::record::{
    ArchiveRow, CancelRecord, EncodeOwner, MemoryEncodeRow, MountAttachmentRow, NodeState,
    OperationDraft, OperationKind, OperationPhase, OperationRecord, PublicationIntentRow,
    RestoreAttempt, RestoreRefusal, RowDraft, Section,
};
use crate::roster::{RowChange, RowObserver};
use crate::sealing::SealingStep;
use crate::shard::{PreparedOperation, PreparedRow};

struct Fixture {
    dir: tempfile::TempDir,
    identity: StoreIdentity,
}

impl Fixture {
    fn new() -> Self {
        Fixture {
            dir: tempfile::tempdir().unwrap(),
            identity: StoreIdentity {
                instance: InstanceId::from_uuid(Uuid::now_v7()),
                boot_id: "boot-1".to_owned(),
            },
        }
    }

    fn config(&self) -> StoreConfig {
        let mut config = StoreConfig::new(self.dir.path());
        config.live_shards = 4;
        config
    }

    fn open(&self) -> NodeStore {
        self.open_with(self.config())
    }

    fn open_with(&self, config: StoreConfig) -> NodeStore {
        NodeStore::open(
            config,
            self.identity.clone(),
            Box::new(RowCountBook::default()),
        )
        .unwrap()
    }
}

fn put(store: &NodeStore, draft: RowDraft) -> Arc<crate::record::SandboxEntry> {
    let prepared = PreparedRow::new(draft.clone()).unwrap();
    store
        .shard_for(&draft.sandbox_id)
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap()
}

fn operation(sandbox: SandboxId, kind: OperationKind) -> OperationDraft {
    OperationDraft {
        operation_id: OperationId::from_uuid(Uuid::now_v7()),
        request_operation_id: None,
        completed_at_ms: None,
        record: OperationRecord {
            sandbox_id: sandbox,
            kind,
            request: None,
            digest: None,
            phase: OperationPhase::Prepared,
            disposition: None,
            result: None,
            error: None,
            quiesce: None,
            encoding: None,
        },
    }
}

#[test]
fn the_first_open_makes_every_database_and_a_reopen_keeps_the_rows() {
    let fixture = Fixture::new();
    let mut draw = Draw::new(1);
    let rows: Vec<_> = (0..20)
        .map(|_| {
            let sandbox = examples::sandbox(&mut draw);
            examples::row_of(&mut draw, sandbox, NodeState::Running)
        })
        .collect();
    {
        let store = fixture.open();
        assert_eq!(store.open_report().shards_made, Some(ShardsMade::First));
        assert_eq!(store.shard_count(), 4);
        for row in &rows {
            put(&store, row.clone());
        }
        assert_eq!(store.live_count(), 20);
    }
    let store = fixture.open();
    assert_eq!(store.open_report().shards_made, None);
    assert_eq!(store.open_report().live_rows, 20);
    for row in &rows {
        let held = store.row(&row.sandbox_id).unwrap();
        assert_eq!(held.record, row.record);
        assert_eq!(held.state, NodeState::Running);
        assert!(held.seq.is_some());
    }
    let book = store
        .ledger()
        .with_book(|book: &mut RowCountBook| book.clone())
        .unwrap();
    assert_eq!(book.live(), 20, "the ledger is rebuilt from the rows");
    // Stamps keep rising across the restart.
    let highest = rows
        .iter()
        .map(|row| store.row(&row.sandbox_id).unwrap().seq.unwrap())
        .max()
        .unwrap();
    let again = put(&store, rows[0].clone());
    assert!(again.seq.unwrap() > highest);
}

fn bound_pages(store: &NodeStore) {
    let writers =
        std::iter::once(store.node().writer()).chain(store.shards().iter().map(|s| s.writer()));
    for writer in writers {
        writer.with_conn(|conn| {
            let pages = backend::page_count(conn).unwrap();
            backend::set_max_page_count(conn, pages).unwrap();
        });
    }
}

fn unbound_pages(store: &NodeStore) {
    let writers =
        std::iter::once(store.node().writer()).chain(store.shards().iter().map(|s| s.writer()));
    for writer in writers {
        writer.with_conn(|conn| {
            backend::set_max_page_count(conn, 1 << 30).unwrap();
        });
    }
}

fn read_only(store: &NodeStore, on: bool) {
    let writers =
        std::iter::once(store.node().writer()).chain(store.shards().iter().map(|s| s.writer()));
    for writer in writers {
        writer.with_conn(|conn| backend::set_query_only(conn, on).unwrap());
    }
}

#[test]
fn a_full_filesystem_refuses_writes_and_keeps_reads_until_a_probe_lands() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(2);
    let kept = examples::sandbox(&mut draw);
    put(
        &store,
        examples::row_of(&mut draw, kept, NodeState::Running),
    );
    assert_eq!(store.write_probe(1), ProbeOutcome::Landed);

    bound_pages(&store);
    // Fill until the bound refuses a write: the store degrades.
    let mut refused = None;
    for _ in 0..500 {
        let sandbox = examples::sandbox(&mut draw);
        let mut draft = examples::row_of(&mut draw, sandbox, NodeState::Running);
        draft.record.metadata.insert(
            "padding".to_owned(),
            format!("{:x}", draw.next()).repeat(200),
        );
        let prepared = PreparedRow::new(draft).unwrap();
        if let Err(error) = store
            .shard_for(&sandbox)
            .write(WriterUse::Admission, |txn| txn.put_row(prepared))
        {
            refused = Some((sandbox, error));
            break;
        }
    }
    let (refused_sandbox, error) = refused.expect("a bounded database refuses a write");
    assert_eq!(
        error.degraded_reason(),
        Some(DegradedReason::Full),
        "{error:?}"
    );
    assert_eq!(store.degraded(), Some(DegradedReason::Full));
    assert!(
        store.row(&refused_sandbox).is_none(),
        "a refused row is not held"
    );

    // Every write is refused at once, without taking the writer.
    let holds = store.shard_for(&kept).writer().holds();
    let draft = examples::row_of(&mut draw, kept, NodeState::Paused);
    let prepared = PreparedRow::new(draft).unwrap();
    let error = store
        .shard_for(&kept)
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap_err();
    assert!(matches!(error, StoreError::Degraded { .. }), "{error:?}");
    assert_eq!(store.shard_for(&kept).writer().holds(), holds);
    let error = store
        .node()
        .write(WriterUse::Metadata, |txn| txn.put_metadata("x", "y"))
        .unwrap_err();
    assert!(matches!(error, StoreError::Degraded { .. }));

    // Reads keep serving: the rows held decoded and the readers.
    assert_eq!(store.row(&kept).unwrap().state, NodeState::Running);
    assert_eq!(
        store
            .shard_for(&kept)
            .read(|view| view.row(&kept))
            .unwrap()
            .unwrap()
            .state,
        NodeState::Running
    );
    assert!(
        store
            .node()
            .read(|view| view.artifacts())
            .unwrap()
            .is_empty()
    );

    // A probe on a filesystem that still refuses writes fails (here: one gone read-only);
    // once writes land again, the probe clears the store.
    read_only(&store, true);
    assert_eq!(
        store.write_probe(2),
        ProbeOutcome::Failed(DegradedReason::ReadOnly)
    );
    assert_eq!(store.degraded(), Some(DegradedReason::ReadOnly));
    read_only(&store, false);
    unbound_pages(&store);
    assert_eq!(store.write_probe(3), ProbeOutcome::Landed);
    assert_eq!(store.degraded(), None);
    let draft = examples::row_of(&mut draw, kept, NodeState::Paused);
    put(&store, draft);
    assert_eq!(store.row(&kept).unwrap().state, NodeState::Paused);
}

#[test]
fn the_write_probe_yields_to_starts_but_not_for_long() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let holds = store.node().writer().holds_of(WriterUse::Probe);
    assert_eq!(store.write_probe(1), ProbeOutcome::Landed);
    let start = store.activity().begin();
    assert_eq!(store.write_probe(2), ProbeOutcome::Skipped);
    assert_eq!(store.write_probe(3), ProbeOutcome::Skipped);
    drop(start);
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(store.write_probe(4), ProbeOutcome::Landed);
    assert_eq!(store.node().writer().holds_of(WriterUse::Probe), holds + 2);
    // A probe older than 30 s is not skipped even while starts run; nor is one while the
    // store refuses writes (not shown here: see the full filesystem test).
    let value = store
        .node()
        .read(|view| view.metadata(crate::layout::WRITE_PROBE))
        .unwrap();
    assert_eq!(value.as_deref(), Some("4"));
}

#[test]
fn a_step_never_erases_a_memory_chain() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(3);
    let sandbox = examples::sandbox(&mut draw);
    let mut paused = examples::row_of(&mut draw, sandbox, NodeState::Paused);
    if paused.record.snapshot.is_none() {
        paused = examples::row_of(&mut draw, sandbox, NodeState::Paused);
    }
    let snapshot = paused.record.snapshot.as_mut().unwrap();
    snapshot.memory_chain = None;
    put(&store, paused.clone());

    // A step reads the row and encodes its body before an encode installs the chain.
    let mut step = paused.clone();
    step.state = NodeState::Resuming;
    let prepared = PreparedRow::new(step.clone()).unwrap();

    let chain = Section::new(serde_json::json!({"document": "sha256:00", "objects": []}));
    let mut encoded = paused.clone();
    encoded.record.snapshot.as_mut().unwrap().memory_chain = chain.clone();
    put(&store, encoded);

    let written = store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap();
    assert_eq!(written.state, NodeState::Resuming);
    assert_eq!(
        written.record.snapshot.as_ref().unwrap().memory_chain,
        chain
    );
    let stored = store
        .shard_for(&sandbox)
        .read(|view| view.row(&sandbox))
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.record.snapshot.unwrap().memory_chain,
        chain,
        "the body was encoded again with the chain"
    );

    // A step onto another checkpoint takes its own (empty) chain.
    let mut other = step.clone();
    let snapshot = other.record.snapshot.as_mut().unwrap();
    snapshot.artifact_id = examples::artifact(&mut draw, sandbox.tenant());
    snapshot.memory_chain = None;
    let written = put(&store, other);
    assert_eq!(written.record.snapshot.as_ref().unwrap().memory_chain, None);
}

#[derive(Default)]
struct Recorder {
    changes: Mutex<Vec<RowChange>>,
}

impl RowObserver for Recorder {
    fn committed(&self, change: &RowChange) {
        self.changes.lock().push(change.clone());
    }
}

#[test]
fn observers_and_the_ledger_see_every_commit_in_order_and_nothing_else() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let recorder = Arc::new(Recorder::default());
    store.observe(recorder.clone());
    let mut draw = Draw::new(4);
    let sandbox = examples::sandbox(&mut draw);
    let creating = examples::row_of(&mut draw, sandbox, NodeState::Creating);
    put(&store, creating.clone());
    let mut running = creating.clone();
    running.state = NodeState::Running;
    put(&store, running.clone());

    // A transaction that fails changes nothing and notifies no one.
    let mut killed = running.clone();
    killed.state = NodeState::Killing;
    let prepared = PreparedRow::new(killed).unwrap();
    let error = store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |txn| {
            txn.put_row(prepared)?;
            crate::error::ConflictSnafu {
                what: "the step changed its mind",
            }
            .fail::<()>()
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict { .. }));
    assert_eq!(store.row(&sandbox).unwrap().state, NodeState::Running);
    assert_eq!(
        store
            .shard_for(&sandbox)
            .read(|view| view.row(&sandbox))
            .unwrap()
            .unwrap()
            .state,
        NodeState::Running
    );

    let mut ended = running.clone();
    ended.state = NodeState::Ended;
    put(&store, ended);
    assert!(store.row(&sandbox).is_none(), "an ended row is not held");
    assert_eq!(
        store.row_any(&sandbox).unwrap().unwrap().state,
        NodeState::Ended
    );

    let changes = recorder.changes.lock();
    let states: Vec<_> = changes
        .iter()
        .map(|change| {
            (
                change.before.as_ref().map(|row| row.state),
                change.after.as_ref().map(|row| row.state),
            )
        })
        .collect();
    assert_eq!(
        states,
        vec![
            (None, Some(NodeState::Creating)),
            (Some(NodeState::Creating), Some(NodeState::Running)),
            (Some(NodeState::Running), Some(NodeState::Ended)),
        ]
    );
    let seqs: Vec<_> = changes
        .iter()
        .map(|change| change.after.as_ref().unwrap().seq.unwrap())
        .collect();
    assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(store.roster_cursor(), *seqs.last().unwrap());
    let book = store
        .ledger()
        .with_book(|book: &mut RowCountBook| book.clone())
        .unwrap();
    assert_eq!(book.live(), 0);
}

#[test]
fn an_operation_carries_the_stamp_of_its_row() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(5);
    let sandbox = examples::sandbox(&mut draw);
    let row = examples::row_of(&mut draw, sandbox, NodeState::Pausing);
    let op = operation(sandbox, OperationKind::Pause);
    let prepared_row = PreparedRow::new(row).unwrap();
    let prepared_op = PreparedOperation::new(op.clone()).unwrap();
    let (entry, begun) = store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |txn| {
            let entry = txn.put_row(prepared_row)?;
            let begun = txn.begin_operation(prepared_op)?;
            Ok((entry, begun))
        })
        .unwrap();
    assert!(!begun.is_replay());
    assert_eq!(begun.entry().seq, entry.seq);
    let read = store
        .shard_for(&sandbox)
        .journal()
        .get(&op.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(read.seq, entry.seq);
    assert_eq!(read.record, op.record);
}

#[test]
fn a_row_on_another_shard_is_refused() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(6);
    let sandbox = examples::sandbox(&mut draw);
    let home = store.shard_for(&sandbox).index();
    let other = &store.shards()[(home + 1) % store.shard_count()];
    let prepared =
        PreparedRow::new(examples::row_of(&mut draw, sandbox, NodeState::Running)).unwrap();
    let error = other
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict { .. }), "{error:?}");
}

fn archive(sandbox: SandboxId, artifact: ArtifactId) -> ArchiveRow {
    ArchiveRow {
        sandbox_id: sandbox,
        artifact_id: artifact,
        stage: "waiting".to_owned(),
        attempt: 0,
        next_at_ms: 0,
        body: BodyCodec::json("archives", &serde_json::json!({})).unwrap(),
        class: crate::ArchiveClass::Archive,
    }
}

fn encode(sandbox: SandboxId, artifact: ArtifactId, owner: EncodeOwner) -> MemoryEncodeRow {
    MemoryEncodeRow {
        artifact_id: artifact,
        sandbox_id: sandbox,
        owner,
        body: BodyCodec::json("memory_encodes", &serde_json::json!({"selected": null})).unwrap(),
    }
}

#[test]
fn the_reconcile_drops_what_no_row_or_sealing_step_stands_on() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(7);

    // A paused row whose checkpoint has its archive and encode: they stand.
    let standing = examples::sandbox(&mut draw);
    let mut row = examples::row_of(&mut draw, standing, NodeState::Paused);
    while row.record.snapshot.is_none() {
        row = examples::row_of(&mut draw, standing, NodeState::Paused);
    }
    let checkpoint = row.record.snapshot.as_ref().unwrap().artifact_id;
    put(&store, row);

    // A step that failed between its two commits: its records name no row.
    let orphan = examples::sandbox(&mut draw);
    let orphan_checkpoint = examples::artifact(&mut draw, orphan.tenant());
    // A step still sealing: its records stand on its sealing step.
    let sealing = examples::sandbox(&mut draw);
    let sealing_checkpoint = examples::artifact(&mut draw, sealing.tenant());
    let guard = store.begin_sealing(SealingStep {
        sandbox_id: sealing,
        artifact_id: sealing_checkpoint,
        directory: "/data/checkpoints/sealing".to_owned(),
    });
    // A fork source's encode is not a pause's: the reconcile leaves it.
    let fork_checkpoint = examples::artifact(&mut draw, orphan.tenant());

    store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_archive(&archive(standing, checkpoint))?;
            txn.put_memory_encode(&encode(standing, checkpoint, EncodeOwner::Pause))?;
            txn.put_archive(&archive(orphan, orphan_checkpoint))?;
            txn.put_memory_encode(&encode(orphan, orphan_checkpoint, EncodeOwner::Pause))?;
            txn.put_archive(&archive(sealing, sealing_checkpoint))?;
            txn.put_memory_encode(&encode(sealing, sealing_checkpoint, EncodeOwner::Pause))?;
            txn.put_memory_encode(&encode(orphan, fork_checkpoint, EncodeOwner::ForkSource))
        })
        .unwrap();

    let named = store.named_checkpoints();
    assert!(named.artifacts.contains(&checkpoint));
    assert!(named.artifacts.contains(&sealing_checkpoint));
    assert!(named.directories.contains("/data/checkpoints/sealing"));

    let report = store.reconcile().unwrap();
    assert_eq!(report.archives, 1);
    assert_eq!(report.memory_encodes, 1);
    let (archives, encodes) = store
        .node()
        .read(|view| Ok((view.archives()?, view.memory_encodes()?)))
        .unwrap();
    let mut kept: Vec<_> = archives.iter().map(|a| a.sandbox_id).collect();
    kept.sort();
    let mut want = vec![standing, sealing];
    want.sort();
    assert_eq!(kept, want);
    assert_eq!(encodes.len(), 3);
    assert!(encodes.iter().all(|e| e.artifact_id != orphan_checkpoint));

    // Once the sealing step ends with no row naming its checkpoint, its records go too.
    drop(guard);
    let report = store.reconcile().unwrap();
    assert_eq!(report.archives, 1);
    assert_eq!(report.memory_encodes, 1);
    assert!(store.reconcile().unwrap().is_empty());
}

#[test]
fn history_retention_deletes_in_batches_and_passes_over_held_mounts() {
    let fixture = Fixture::new();
    let mut config = fixture.config();
    config.live_shards = 1;
    config.history_batch = 2;
    config.terminal_retention = Duration::from_secs(60);
    let store = fixture.open_with(config);
    let shard = &store.shards()[0];
    let mut draw = Draw::new(8);
    let now = 1_800_000_000_000i64;
    let old = now - 61_000;

    let mut ended = Vec::new();
    for _ in 0..5 {
        let sandbox = examples::sandbox(&mut draw);
        let mut row = examples::row_of(&mut draw, sandbox, NodeState::Ended);
        row.updated_at_ms = old;
        put(&store, row);
        ended.push(sandbox);
    }
    // One ended recently, and one alive: both stay.
    let recent = examples::sandbox(&mut draw);
    let mut row = examples::row_of(&mut draw, recent, NodeState::Ended);
    row.updated_at_ms = now - 1_000;
    put(&store, row);
    let alive = examples::sandbox(&mut draw);
    let mut row = examples::row_of(&mut draw, alive, NodeState::Running);
    row.updated_at_ms = old;
    put(&store, row);

    // An ended row whose mount is not released is passed over.
    store
        .node()
        .write(WriterUse::Mounts, |txn| {
            txn.put_mount_attachment(&MountAttachmentRow {
                sandbox_id: ended[0],
                mount_name: "data".to_owned(),
                session_id: "s-1".to_owned(),
                body: crate::body::JsonBody::empty(),
            })
        })
        .unwrap();

    // Three finished operations past retention, one in flight; refusals past their keep.
    shard
        .write(WriterUse::Step, |txn| {
            for index in 0..3 {
                let mut op = operation(alive, OperationKind::Touch);
                op.completed_at_ms = Some(old + index);
                txn.put_operation(PreparedOperation::new(op)?)?;
            }
            txn.put_operation(PreparedOperation::new(operation(
                alive,
                OperationKind::Kill,
            ))?)?;
            txn.put_restore_refusal(&RestoreRefusal {
                sandbox_id: alive,
                tenancy: agentrun_identity::Tenancy(1),
                keep_until_ms: now - 1,
            })?;
            for (sandbox_id, keep_until_ms) in [(alive, now - 1), (recent, now + 1)] {
                txn.put_restore_attempt(&RestoreAttempt {
                    sandbox_id,
                    tenancy: agentrun_identity::Tenancy(2),
                    digest: agentrun_identity::SemanticDigest::of_bytes(b"a restore"),
                    keep_until_ms,
                    failure: None,
                })?;
            }
            txn.put_cancellation(&CancelRecord {
                sandbox_id: recent,
                placement_operation_id: None,
                keep_until_ms: now + 1,
                ended: None,
            })
        })
        .unwrap();
    // A publication ended past retention, and one still running.
    store
        .node()
        .write(WriterUse::Publications, |txn| {
            for (index, ended_at) in [Some(old), None].into_iter().enumerate() {
                txn.insert_publication_intent(&PublicationIntentRow {
                    artifact_id: examples::artifact(&mut draw, alive.tenant()),
                    phase: if ended_at.is_some() {
                        "done"
                    } else {
                        "uploading"
                    }
                    .to_owned(),
                    updated_at_ms: old + index as i64,
                    ended_at_ms: ended_at,
                    body: crate::body::JsonBody::empty(),
                })?;
            }
            Ok(())
        })
        .unwrap();

    let report = store.history_pass(now).unwrap();
    assert_eq!(report.rows, 4, "{report:?}");
    assert_eq!(report.passed_over, 1);
    assert_eq!(report.operations, 3);
    assert_eq!(report.refusals, 2, "a refusal and an attempt");
    let attempt = |id| shard.read(|view| view.restore_attempt(&id)).unwrap();
    assert!(attempt(alive).is_none());
    assert!(attempt(recent).is_some());
    assert_eq!(report.node_rows, 1);
    assert!(report.holds >= 3, "batches of two: {report:?}");

    assert!(store.row_any(&ended[0]).unwrap().is_some());
    for sandbox in &ended[1..] {
        assert!(store.row_any(sandbox).unwrap().is_none());
    }
    assert!(store.row_any(&recent).unwrap().is_some());
    assert!(store.row(&alive).is_some());
    assert_eq!(shard.journal().in_flight().unwrap().len(), 1);
    assert!(
        shard
            .read(|view| view.cancellation(&recent))
            .unwrap()
            .is_some()
    );

    // A pass with nothing due takes no writer.
    let holds = shard.writer().holds() + store.node().writer().holds();
    let report = store.history_pass(now).unwrap();
    assert_eq!(report.holds, 0, "{report:?}");
    assert_eq!(report.passed_over, 1);
    assert_eq!(
        shard.writer().holds() + store.node().writer().holds(),
        holds
    );
}

#[test]
fn the_searches_of_live_rows_read_the_held_rows() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(9);
    let mut due = Vec::new();
    for (index, state) in [
        NodeState::Running,
        NodeState::Running,
        NodeState::Paused,
        NodeState::Warm,
        NodeState::Creating,
    ]
    .into_iter()
    .enumerate()
    {
        let sandbox = examples::sandbox(&mut draw);
        let mut row = examples::row_of(&mut draw, sandbox, state);
        row.record.deadline_ms = if index % 2 == 0 { 100 } else { 10_000 };
        if state.has_deadline() && row.record.deadline_ms <= 1_000 {
            due.push(sandbox);
        }
        put(&store, row);
    }
    let counts = store.state_counts();
    assert_eq!(counts.get(&NodeState::Running), Some(&2));
    assert_eq!(counts.get(&NodeState::Paused), Some(&1));
    assert_eq!(counts.get(&NodeState::Warm), Some(&1));
    let mut expired: Vec<_> = store
        .expired(1_000)
        .iter()
        .map(|row| row.sandbox_id)
        .collect();
    expired.sort();
    due.sort();
    assert_eq!(expired, due, "a paused or warm row has no deadline");
    assert_eq!(store.live_rows().len(), 5);
}

#[test]
fn every_checkpoint_pass_runs_at_the_writers_level_and_truncates_only_when_quiet() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let levels = store.checkpoint_synchronous().unwrap();
    let names: Vec<_> = levels.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["node", "live-0", "live-1", "live-2", "live-3"]);
    for (name, level) in levels {
        assert_eq!(level, 0, "{name} checkpoints with synchronous=OFF");
    }
    // More than 16 MiB of log.
    let value = "x".repeat(1 << 20);
    store
        .node()
        .write(WriterUse::Metadata, |txn| {
            for index in 0..20 {
                txn.put_metadata(&format!("padding-{index}"), &value)?;
            }
            Ok(())
        })
        .unwrap();
    let start = store.activity().begin();
    let outcomes = store.checkpoint_pass().unwrap();
    assert_eq!(outcomes.len(), 5);
    let node = &outcomes[0];
    assert_eq!(node.database, "node");
    assert!(!node.busy);
    assert_eq!(node.log_frames, node.checkpointed_frames);
    assert_eq!(node.truncate, Truncate::NotDue, "a start runs");
    assert!(node.wal_bytes > 16 << 20);
    drop(start);
    std::thread::sleep(Duration::from_millis(1_050));
    let outcomes = store.checkpoint_pass().unwrap();
    assert_eq!(outcomes[0].truncate, Truncate::Done);
    assert_eq!(outcomes[0].wal_bytes, 0);

    let handle = store.spawn_checkpointer().unwrap();
    handle.wake();
    drop(handle);
}

#[test]
fn a_thread_never_holds_two_writers() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(10);
    let sandbox = examples::sandbox(&mut draw);
    let home = store.shard_for(&sandbox).index();
    let other = &store.shards()[(home + 1) % store.shard_count()];
    let error = store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |_| {
            other.write(WriterUse::Step, |_| Ok(()))?;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::LockOrder { .. }), "{error:?}");
    let error = store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |_| {
            store.node().write(WriterUse::StepRecords, |_| Ok(()))
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::LockOrder { .. }), "{error:?}");
    let error = store
        .node()
        .write(WriterUse::StepRecords, |_| {
            store.shard_for(&sandbox).write(WriterUse::Step, |_| Ok(()))
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::LockOrder { .. }), "{error:?}");
    // Only a reconcile takes the node database's writer under a shard's.
    store
        .shard_for(&sandbox)
        .write(WriterUse::Reconcile, |_| {
            store.node().write(WriterUse::Reconcile, |_| Ok(()))
        })
        .unwrap();
    // The refusals left nothing held.
    store
        .node()
        .write(WriterUse::Metadata, |txn| txn.put_metadata("k", "v"))
        .unwrap();
}

#[test]
fn the_node_database_keeps_the_sequence_floor_across_a_reboot() {
    let fixture = Fixture::new();
    let mut draw = Draw::new(11);
    let sandbox = examples::sandbox(&mut draw);
    let first = {
        let store = fixture.open();
        put(
            &store,
            examples::row_of(&mut draw, sandbox, NodeState::Running),
        )
        .seq
        .unwrap()
    };
    // The reopen copies the shards' floor into the node database.
    drop(fixture.open());
    let rebooted = NodeStore::open(
        fixture.config(),
        StoreIdentity {
            instance: InstanceId::from_uuid(Uuid::now_v7()),
            boot_id: "boot-2".to_owned(),
        },
        Box::new(RowCountBook::default()),
    )
    .unwrap();
    assert_eq!(
        rebooted.open_report().shards_made,
        Some(ShardsMade::AnotherIncarnation)
    );
    let floor: u64 = rebooted
        .node()
        .read(|view| view.metadata(crate::layout::SEQUENCE_FLOOR))
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    assert!(floor > first.0);
    let other = examples::sandbox(&mut draw);
    let next = put(
        &rebooted,
        examples::row_of(&mut draw, other, NodeState::Running),
    )
    .seq
    .unwrap();
    // The floor is 30 s ahead of the first stamp: only the stored floor puts the next one
    // above it.
    assert!(next.0 >= floor, "{next:?} below the stored floor {floor}");
}

#[test]
fn a_probe_that_meets_a_held_lock_says_nothing_of_the_filesystem() {
    use snafu::IntoError;
    let failure = |code: i32| {
        crate::error::SqliteSnafu {
            database: "node".to_owned(),
            what: "land the write probe",
        }
        .into_error(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            None,
        ))
    };
    assert_eq!(
        super::probe_verdict(&failure(rusqlite::ffi::SQLITE_BUSY)),
        None
    );
    assert_eq!(
        super::probe_verdict(&failure(rusqlite::ffi::SQLITE_LOCKED)),
        None
    );
    assert_eq!(
        super::probe_verdict(&failure(rusqlite::ffi::SQLITE_READONLY)),
        Some(DegradedReason::ReadOnly)
    );
    assert_eq!(
        super::probe_verdict(&failure(rusqlite::ffi::SQLITE_FULL)),
        Some(DegradedReason::Full)
    );
    // A refusal the store cannot name is read as the filesystem's.
    assert_eq!(
        super::probe_verdict(&failure(rusqlite::ffi::SQLITE_ERROR)),
        Some(DegradedReason::Io)
    );

    // A probe while another connection holds the node database's write lock answers busy and
    // leaves the store taking writes.
    let fixture = Fixture::new();
    let store = fixture.open();
    let holder = rusqlite::Connection::open(fixture.config().node_path()).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(store.write_probe(1), ProbeOutcome::Busy);
    assert_eq!(store.degraded(), None);
    holder.execute_batch("ROLLBACK").unwrap();
    assert_eq!(store.write_probe(2), ProbeOutcome::Landed);
}

/// The bytes the logs of the shards hold.
fn shard_logs(fixture: &Fixture) -> u64 {
    std::fs::read_dir(fixture.dir.path())
        .unwrap()
        .flatten()
        .filter(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            name.starts_with("live-") && name.ends_with("-wal")
        })
        .map(|file| file.metadata().unwrap().len())
        .sum()
}

#[test]
fn a_step_writes_the_page_of_its_row_and_no_page_of_an_index() {
    const STEPS: u64 = 20;
    // A page of the log: its frame header and the page.
    const FRAME: u64 = 24 + 4096;
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut draw = Draw::new(7);
    let sandbox = examples::sandbox(&mut draw);
    let mut row = examples::row_of(&mut draw, sandbox, NodeState::Running);
    // A body that fits its page, and an operation of its own.
    row.record.metadata.clear();
    row.record.labels.clear();
    row.placement_operation_id = Some(OperationId::from_uuid(Uuid::now_v7()));
    row.take_operation_id = None;
    let mut step = operation(sandbox, OperationKind::Pause);
    let write_operation = |step: &OperationDraft| {
        let prepared = PreparedOperation::new(step.clone()).unwrap();
        store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.put_operation(prepared))
            .unwrap();
    };
    put(&store, row.clone());
    write_operation(&step);

    let before = shard_logs(&fixture);
    for at in 0..STEPS {
        row.updated_at_ms += 1;
        row.record.deadline_ms = i64::try_from(at).unwrap();
        put(&store, row.clone());
    }
    let rows = shard_logs(&fixture) - before;
    // One page each, and at most a few for the roster's floor.
    assert!(
        rows <= (STEPS + 4) * FRAME,
        "{} pages for {STEPS} steps",
        rows / FRAME
    );

    let before = shard_logs(&fixture);
    for phase in [OperationPhase::Checkpointing, OperationPhase::Prepared]
        .into_iter()
        .cycle()
        .take(STEPS as usize)
    {
        step.record.phase = phase;
        write_operation(&step);
    }
    let operations = shard_logs(&fixture) - before;
    assert!(
        operations <= (STEPS + 1) * FRAME,
        "{} pages for {STEPS} rewrites",
        operations / FRAME
    );

    // The writes that do move an index entry still do.
    let take = OperationId::from_uuid(Uuid::now_v7());
    row.take_operation_id = Some(take);
    put(&store, row.clone());
    step.completed_at_ms = Some(9);
    write_operation(&step);
    drop(store);
    let store = fixture.open();
    let shard = store.shard_for(&sandbox);
    let taken = shard.read(|view| view.row_by_take(&take)).unwrap().unwrap();
    assert_eq!(taken.sandbox_id, sandbox);
    assert_eq!(taken.record.deadline_ms, row.record.deadline_ms);
    assert!(shard.journal().in_flight().unwrap().is_empty());
}
