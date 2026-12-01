//! Readers beside one writer: every read sees one committed transaction whole, the rows held
//! decoded never move backwards, and the writers of different shards run side by side.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_identity::{OperationId, RosterSequence, SandboxId};
use agentrun_node_store::{
    NodeState, NodeStore, OperationKind, PreparedRow, RowChange, RowObserver, WriterUse,
};
use parking_lot::Mutex;

const STEPS: i64 = 300;

/// Each step writes the row and its operation in one transaction, both naming the step.
fn step(store: &NodeStore, sandbox: SandboxId, op: OperationId, index: i64) {
    let mut row = common::draft(sandbox, NodeState::Running, common::record());
    row.updated_at_ms = index;
    row.record
        .metadata
        .insert("step".to_owned(), index.to_string());
    let row = PreparedRow::new(row).unwrap();
    let mut draft = common::operation(op, sandbox, OperationKind::Touch, None);
    draft.completed_at_ms = Some(index);
    let draft = common::prepared(draft);
    store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |txn| {
            txn.put_row(row)?;
            txn.put_operation(draft)
        })
        .unwrap();
}

#[derive(Default)]
struct Order {
    seen: Mutex<BTreeMap<usize, Vec<RosterSequence>>>,
}

impl RowObserver for Order {
    fn committed(&self, change: &RowChange) {
        let seq = change.after.as_ref().and_then(|row| row.seq).unwrap();
        self.seen.lock().entry(change.shard).or_default().push(seq);
    }
}

#[test]
fn readers_see_whole_transactions_while_one_writer_steps() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(common::open(dir.path(), 2, &common::identity("boot")));
    let sandbox = common::sandbox();
    let op = common::operation_id();
    step(&store, sandbox, op, 0);

    let done = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let store = Arc::clone(&store);
        let done = Arc::clone(&done);
        readers.push(std::thread::spawn(move || {
            let mut reads = 0u64;
            let mut last_table = -1i64;
            let mut last_held = -1i64;
            while !done.load(Ordering::Acquire) {
                // A reader's snapshot holds the row and its operation of one transaction.
                let (row, operation) = store
                    .shard_for(&sandbox)
                    .read(|view| Ok((view.row(&sandbox)?, view.operation(&op)?)))
                    .unwrap();
                let row = row.unwrap();
                let operation = operation.unwrap();
                assert_eq!(Some(row.updated_at_ms), operation.completed_at_ms);
                assert_eq!(row.record.metadata["step"], row.updated_at_ms.to_string());
                assert_eq!(
                    operation.seq, row.seq,
                    "the operation carries its row's stamp"
                );
                assert!(row.updated_at_ms >= last_table, "a reader never goes back");
                last_table = row.updated_at_ms;

                // The rows held decoded move forward only.
                let held = store.row(&sandbox).unwrap();
                assert!(held.updated_at_ms >= last_held);
                last_held = held.updated_at_ms;
                reads += 1;
            }
            reads
        }));
    }

    for index in 1..=STEPS {
        step(&store, sandbox, op, index);
    }
    done.store(true, Ordering::Release);
    let reads: u64 = readers
        .into_iter()
        .map(|reader| reader.join().unwrap())
        .sum();
    assert!(reads > 0);
    assert_eq!(store.row(&sandbox).unwrap().updated_at_ms, STEPS);
    assert_eq!(
        store.shard_for(&sandbox).writer().holds_of(WriterUse::Step),
        STEPS as u64 + 1
    );
}

#[test]
fn the_writers_of_different_shards_commit_side_by_side() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(common::open(dir.path(), 4, &common::identity("boot")));
    let order = Arc::new(Order::default());
    store.observe(order.clone());

    // One sandbox per shard, each stepped by its own thread.
    let mut sandboxes = Vec::new();
    while sandboxes.len() < store.shard_count() {
        let sandbox = common::sandbox();
        let index = store.shard_for(&sandbox).index();
        if sandboxes
            .iter()
            .all(|other: &SandboxId| store.shard_for(other).index() != index)
        {
            sandboxes.push(sandbox);
        }
    }
    let writers: Vec<_> = sandboxes
        .iter()
        .map(|sandbox| {
            let store = Arc::clone(&store);
            let sandbox = *sandbox;
            std::thread::spawn(move || {
                let op = common::operation_id();
                for index in 0..100 {
                    step(&store, sandbox, op, index);
                }
            })
        })
        .collect();
    let reader = {
        let store = Arc::clone(&store);
        let sandboxes = sandboxes.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                for sandbox in &sandboxes {
                    if let Some(row) = store.row(sandbox) {
                        assert_eq!(row.record.metadata["step"], row.updated_at_ms.to_string());
                    }
                }
                let _ = store.state_counts();
            }
        })
    };
    for writer in writers {
        writer.join().unwrap();
    }
    reader.join().unwrap();

    // Each shard's observers saw its commits in commit order, under its writer.
    let seen = order.seen.lock();
    assert_eq!(seen.len(), store.shard_count());
    let mut all = Vec::new();
    for stamps in seen.values() {
        assert_eq!(stamps.len(), 100);
        assert!(stamps.windows(2).all(|pair| pair[0] < pair[1]));
        all.extend(stamps.iter().copied());
    }
    // One sequence source: no stamp is minted twice, and the cursor reached the last.
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count);
    assert_eq!(store.roster_cursor(), *all.last().unwrap());
    assert_eq!(store.live_count(), store.shard_count());
}
