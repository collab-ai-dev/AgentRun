//! The writer holds of the common flows: a create holds its shard's writer twice and the node
//! database's never; a local pause holds its shard's three times and the node database's once;
//! a local resume holds its shard's twice, and the node database's once more only when the
//! pause left an archive or a pending encode.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use agentrun_error::Disposition;
use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_store::{
    ArchiveRow, ArtifactRow, BodyCodec, EncodeOwner, MemoryEncodeRow, NodeState, NodeStore,
    OperationKind, OperationPhase, PreparedRow, RowCountBook, SealingStep, StoreWriter, WriterUse,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Holds {
    shard: u64,
    node: u64,
}

fn holds(store: &NodeStore, sandbox: &SandboxId) -> Holds {
    Holds {
        shard: store.shard_for(sandbox).writer().holds(),
        node: store.node().writer().holds(),
    }
}

fn delta(before: Holds, after: Holds) -> (u64, u64) {
    (after.shard - before.shard, after.node - before.node)
}

/// A create by boot: the row admitted, then the row running.
fn create(store: &NodeStore, sandbox: SandboxId) {
    let mut row = common::draft(sandbox, NodeState::Creating, common::record());
    row.placement_operation_id = Some(common::operation_id());
    let admitted = PreparedRow::new(row.clone()).unwrap();
    row.state = NodeState::Running;
    row.record.backend_id = None;
    let running = PreparedRow::new(row).unwrap();
    let shard = store.shard_for(&sandbox);
    shard
        .write(WriterUse::Admission, |txn| {
            // The admitting transaction reads the cancel records and the replay, and takes the
            // start's room under the ledger.
            assert!(txn.view().cancellation(&sandbox)?.is_none());
            assert!(txn.row(&sandbox)?.is_none());
            txn.ledger(|book| {
                let counts = book.as_any().downcast_ref::<RowCountBook>().unwrap();
                assert!(counts.live() < 4_096);
            });
            txn.put_row(admitted)
        })
        .unwrap();
    shard
        .write(WriterUse::Step, |txn| txn.put_row(running))
        .unwrap();
}

/// A local pause: accepted, stopped, then sealed onto the checkpoint the node database recorded.
fn pause(store: &NodeStore, sandbox: SandboxId, leave: bool) -> ArtifactId {
    let shard = store.shard_for(&sandbox);
    let held = store.row(&sandbox).unwrap();
    let op_id = common::operation_id();
    let checkpoint = common::checkpoint(sandbox);

    let op = common::operation(
        op_id,
        sandbox,
        OperationKind::Pause,
        Some(common::digest("p")),
    );
    let accepted_op = common::prepared(op.clone());
    let mut pausing = held.to_draft();
    pausing.state = NodeState::Pausing;
    let accepted_row = PreparedRow::new(pausing.clone()).unwrap();
    shard
        .write(WriterUse::Step, |txn| {
            let begun = txn.begin_operation(accepted_op)?;
            assert!(!begun.is_replay());
            txn.put_row(accepted_row)
        })
        .unwrap();

    let mut stopped = op.clone();
    stopped.record.phase = OperationPhase::Checkpointing;
    let stopped = common::prepared(stopped);
    shard
        .write(WriterUse::Step, |txn| txn.put_operation(stopped))
        .unwrap();

    // What the paused row will stand on commits first, under the node database's writer alone,
    // while the step is sealing.
    let sealing = store.begin_sealing(SealingStep {
        sandbox_id: sandbox,
        artifact_id: checkpoint,
        directory: format!("/data/checkpoints/{checkpoint}"),
    });
    let artifact = ArtifactRow {
        artifact_id: checkpoint,
        kind: "checkpoint".to_owned(),
        created_at_ms: 1,
        body: BodyCodec::json("artifacts", &serde_json::json!({"sandbox": sandbox})).unwrap(),
    };
    store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_artifact(&artifact)?;
            if leave {
                txn.put_archive(&ArchiveRow {
                    sandbox_id: sandbox,
                    artifact_id: checkpoint,
                    stage: "waiting".to_owned(),
                    attempt: 0,
                    next_at_ms: 0,
                    body: agentrun_node_store::JsonBody::empty(),
                    class: agentrun_node_store::ArchiveClass::Archive,
                })?;
                txn.put_memory_encode(&MemoryEncodeRow {
                    artifact_id: checkpoint,
                    sandbox_id: sandbox,
                    owner: EncodeOwner::Pause,
                    body: agentrun_node_store::JsonBody::empty(),
                })?;
            }
            Ok(())
        })
        .unwrap();

    let mut sealed_op = op;
    sealed_op.record.phase = OperationPhase::Applied;
    sealed_op.record.disposition = Some(Disposition::Applied);
    sealed_op.completed_at_ms = Some(2);
    let sealed_op = common::prepared(sealed_op);
    let mut paused = pausing;
    paused.state = NodeState::Paused;
    paused.record.deadline_ms = i64::MAX;
    paused.record.snapshot = Some(common::snapshot(checkpoint));
    let sealed_row = PreparedRow::new(paused).unwrap();
    let permit = store.background_permit();
    shard
        .write(WriterUse::Seal, |txn| {
            txn.put_row(sealed_row)?;
            txn.put_operation(sealed_op)
        })
        .unwrap();
    drop(permit);
    drop(sealing);
    checkpoint
}

/// A local resume: resuming, then running.
fn resume(store: &NodeStore, sandbox: SandboxId, checkpoint: ArtifactId) {
    let shard = store.shard_for(&sandbox);
    let held = store.row(&sandbox).unwrap();
    let op = common::operation(
        common::operation_id(),
        sandbox,
        OperationKind::Resume,
        Some(common::digest("r")),
    );
    let mut resuming = held.to_draft();
    resuming.state = NodeState::Resuming;
    let resuming_row = PreparedRow::new(resuming.clone()).unwrap();
    let accepted = common::prepared(op.clone());
    shard
        .write(WriterUse::Step, |txn| {
            txn.begin_operation(accepted)?;
            txn.put_row(resuming_row)
        })
        .unwrap();

    // The pause left an archive or an encode: the resume ends them, once.
    let left = store
        .node()
        .read(|view| {
            Ok(view.archive(&sandbox)?.is_some() || view.pausing_encode(&sandbox)?.is_some())
        })
        .unwrap();
    if left {
        store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.delete_archive(&sandbox)?;
                txn.delete_memory_encode(&checkpoint)?;
                Ok(())
            })
            .unwrap();
    }

    let mut running = resuming;
    running.state = NodeState::Running;
    let running_row = PreparedRow::new(running).unwrap();
    let mut done = op;
    done.record.phase = OperationPhase::Applied;
    done.completed_at_ms = Some(3);
    let done = common::prepared(done);
    shard
        .write(WriterUse::Step, |txn| {
            txn.put_row(running_row)?;
            txn.put_operation(done)
        })
        .unwrap();
}

fn uses(writer: &StoreWriter) -> Vec<(WriterUse, u64)> {
    WriterUse::ALL
        .iter()
        .map(|use_| (*use_, writer.holds_of(*use_)))
        .filter(|(_, count)| *count > 0)
        .collect()
}

#[test]
fn the_common_flows_hold_the_writers_as_counted() {
    let dir = tempfile::tempdir().unwrap();
    let store = common::open(dir.path(), 8, &common::identity("boot"));
    let sandbox = common::sandbox();

    let before = holds(&store, &sandbox);
    create(&store, sandbox);
    let after_create = holds(&store, &sandbox);
    assert_eq!(delta(before, after_create), (2, 0), "create: 2 and 0");
    assert_eq!(store.row(&sandbox).unwrap().state, NodeState::Running);

    let checkpoint = pause(&store, sandbox, false);
    let after_pause = holds(&store, &sandbox);
    assert_eq!(
        delta(after_create, after_pause),
        (3, 1),
        "local pause: 3 and 1"
    );
    let paused = store.row(&sandbox).unwrap();
    assert_eq!(paused.state, NodeState::Paused);
    assert_eq!(paused.record.checkpoint(), Some(&checkpoint));

    resume(&store, sandbox, checkpoint);
    let after_resume = holds(&store, &sandbox);
    assert_eq!(delta(after_pause, after_resume), (2, 0), "local resume: 2");
    assert_eq!(store.row(&sandbox).unwrap().state, NodeState::Running);

    // Every hold named its use.
    let shard_uses = uses(store.shard_for(&sandbox).writer());
    assert!(
        shard_uses.contains(&(WriterUse::Admission, 1)),
        "{shard_uses:?}"
    );
    assert!(shard_uses.contains(&(WriterUse::Seal, 1)), "{shard_uses:?}");
    assert!(shard_uses.contains(&(WriterUse::Step, 5)), "{shard_uses:?}");
}

#[test]
fn a_resume_after_a_pause_that_left_records_holds_the_node_database_once_more() {
    let dir = tempfile::tempdir().unwrap();
    let store = common::open(dir.path(), 8, &common::identity("boot"));
    let sandbox = common::sandbox();
    create(&store, sandbox);

    let before_pause = holds(&store, &sandbox);
    let checkpoint = pause(&store, sandbox, true);
    let after_pause = holds(&store, &sandbox);
    assert_eq!(
        delta(before_pause, after_pause),
        (3, 1),
        "the archive and the encode commit in the same node hold"
    );
    // The records stand on the paused row: no reconcile drops them.
    assert!(store.reconcile().unwrap().is_empty());

    resume(&store, sandbox, checkpoint);
    let after_resume = holds(&store, &sandbox);
    assert_eq!(delta(after_pause, after_resume), (2, 1));
    let left = store
        .node()
        .read(|view| Ok((view.archive(&sandbox)?, view.pausing_encode(&sandbox)?)))
        .unwrap();
    assert_eq!(left, (None, None));
}

#[test]
fn many_sandboxes_hold_only_their_own_shards() {
    let dir = tempfile::tempdir().unwrap();
    let store = common::open(dir.path(), 8, &common::identity("boot"));
    let before: Vec<u64> = store.shards().iter().map(|s| s.writer().holds()).collect();
    let sandboxes: Vec<SandboxId> = (0..64).map(|_| common::sandbox()).collect();
    for sandbox in &sandboxes {
        create(&store, *sandbox);
    }
    let mut expected = before.clone();
    for sandbox in &sandboxes {
        expected[store.shard_for(sandbox).index()] += 2;
    }
    let after: Vec<u64> = store.shards().iter().map(|s| s.writer().holds()).collect();
    assert_eq!(after, expected);
    assert_eq!(store.live_count(), 64);
    let counts = store
        .ledger()
        .with_book(|book: &mut RowCountBook| book.live())
        .unwrap();
    assert_eq!(counts, 64);
}
