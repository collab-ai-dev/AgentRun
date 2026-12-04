//! The operation journal of idempotent node operations: an operation is journaled before its
//! first side effect; a replay with the same request digest answers the record, and one with
//! another digest is refused `idempotency_conflict`, across a restart too.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use agentrun_error::{Disposition, ErrorExt, InternalCode, PublicCode, StatusCode};
use agentrun_identity::OperationId;
use agentrun_node_store::{
    Begun, NodeState, OperationKind, OperationPhase, PreparedRow, StoreError, WriterUse,
};

#[test]
fn a_replay_answers_the_record_and_another_digest_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandbox = common::sandbox();
    let op_id = OperationId::mutation(common::tenant(), &sandbox.to_string(), "pause-key-1");
    let draft = common::operation(
        op_id,
        sandbox,
        OperationKind::Pause,
        Some(common::digest("{\"keep_memory\":true}")),
    );
    {
        let store = common::open(dir.path(), 4, &identity);
        common::put(
            &store,
            common::draft(sandbox, NodeState::Running, common::record()),
        );
        let shard = store.shard_for(&sandbox);
        let mut pausing = store.row(&sandbox).unwrap().to_draft();
        pausing.state = NodeState::Pausing;
        let row = PreparedRow::new(pausing).unwrap();
        let first = shard
            .write(WriterUse::Step, |txn| {
                let begun = txn.begin_operation(common::prepared(draft.clone()))?;
                txn.put_row(row)?;
                Ok(begun)
            })
            .unwrap();
        let Begun::Started(started) = first else {
            panic!("a new operation starts");
        };
        assert_eq!(started.record, draft.record);

        // The same request again: a replay, answered from the record, writing nothing.
        let holds = shard.writer().holds();
        let replay = shard
            .write(WriterUse::Step, |txn| {
                txn.begin_operation(common::prepared(draft.clone()))
            })
            .unwrap();
        assert!(replay.is_replay());
        assert_eq!(replay.entry().record, draft.record);
        assert_eq!(shard.writer().holds(), holds + 1);

        // Another request under the same operation: refused, and the record is untouched.
        let mut other = draft.clone();
        other.record.digest = Some(common::digest("{\"keep_memory\":false}"));
        let error = shard
            .write(WriterUse::Step, |txn| {
                txn.begin_operation(common::prepared(other.clone()))
            })
            .unwrap_err();
        assert!(error.is_idempotency_conflict(), "{error:?}");
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::IdempotencyConflict)
        );
        assert_eq!(
            InternalCode::IdempotencyConflict
                .public_answer(agentrun_error::OperationKind::Other)
                .unwrap()
                .code,
            PublicCode::IdempotencyConflict
        );
        // A conflicting replay inside a step leaves nothing of the step.
        let mut killing = store.row(&sandbox).unwrap().to_draft();
        killing.state = NodeState::Killing;
        let killing = PreparedRow::new(killing).unwrap();
        let error = shard
            .write(WriterUse::Step, |txn| {
                txn.put_row(killing)?;
                txn.begin_operation(common::prepared(other.clone()))
            })
            .unwrap_err();
        assert!(matches!(error, StoreError::IdempotencyConflict { .. }));
        assert_eq!(store.row(&sandbox).unwrap().state, NodeState::Pausing);
        // A digest that is absent is another digest too.
        let mut bare = draft.clone();
        bare.record.digest = None;
        assert!(
            shard
                .write(WriterUse::Step, |txn| txn
                    .begin_operation(common::prepared(bare)))
                .unwrap_err()
                .is_idempotency_conflict()
        );
        // So is another kind under the same ID.
        let mut kill = draft.clone();
        kill.record.kind = OperationKind::Kill;
        assert!(
            shard
                .write(WriterUse::Step, |txn| txn
                    .begin_operation(common::prepared(kill)))
                .unwrap_err()
                .is_idempotency_conflict()
        );
        let stored = shard.journal().get(&op_id).unwrap().unwrap();
        assert_eq!(stored.record, draft.record);

        // The operation finishes; its record carries the disposition.
        let mut done = draft.clone();
        done.record.phase = OperationPhase::Applied;
        done.record.disposition = Some(Disposition::Applied);
        done.completed_at_ms = Some(1_800_000_000_500);
        shard
            .write(WriterUse::Seal, |txn| {
                txn.put_operation(common::prepared(done.clone()))
            })
            .unwrap();
    }

    // After a restart the record still answers replays and refuses conflicts.
    let store = common::open(dir.path(), 4, &identity);
    let shard = store.shard_for(&sandbox);
    let replay = shard
        .write(WriterUse::Step, |txn| {
            txn.begin_operation(common::prepared(draft.clone()))
        })
        .unwrap();
    let Begun::Replay(entry) = replay else {
        panic!("a replay after a restart");
    };
    assert_eq!(entry.record.phase, OperationPhase::Applied);
    assert_eq!(entry.record.disposition, Some(Disposition::Applied));
    assert_eq!(entry.completed_at_ms, Some(1_800_000_000_500));
    let mut other = draft;
    other.record.digest = Some(common::digest("another"));
    assert!(
        shard
            .write(WriterUse::Step, |txn| txn
                .begin_operation(common::prepared(other)))
            .unwrap_err()
            .is_idempotency_conflict()
    );
    assert!(shard.journal().in_flight().unwrap().is_empty());
}

#[test]
fn operations_in_flight_are_what_a_restart_replays() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandboxes: Vec<_> = (0..6).map(|_| common::sandbox()).collect();
    let mut ids = Vec::new();
    {
        let store = common::open(dir.path(), 2, &identity);
        for (index, sandbox) in sandboxes.iter().enumerate() {
            let mut op = common::operation(
                common::operation_id(),
                *sandbox,
                OperationKind::Resume,
                Some(common::digest("resume")),
            );
            if index % 2 == 0 {
                op.completed_at_ms = Some(1);
            } else {
                ids.push(op.operation_id);
            }
            store
                .shard_for(sandbox)
                .write(WriterUse::Step, |txn| {
                    txn.begin_operation(common::prepared(op))
                })
                .unwrap();
        }
    }
    let store = common::open(dir.path(), 2, &identity);
    let mut in_flight: Vec<_> = store
        .shards()
        .iter()
        .flat_map(|shard| shard.journal().in_flight().unwrap())
        .map(|entry| entry.operation_id)
        .collect();
    in_flight.sort();
    ids.sort();
    assert_eq!(in_flight, ids);
}
