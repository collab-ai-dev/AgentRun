//! What survives a crash of the control process, and what refuses the open.
//!
//! The crash test runs the writer in a child process (this test binary again) and aborts it
//! between two steps, or inside a step's transaction, then reopens the store in the parent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::process::{Command, Stdio};

use agentrun_error::Disposition;
use agentrun_identity::{InstanceId, SandboxId};
use agentrun_node_store::{
    ArchiveRow, ArtifactRow, JsonBody, NODE_LAYOUT, NodeState, NodeStore, OperationKind,
    OperationPhase, PreparedRow, RowCountBook, SHARD_LAYOUT, SealingStep, ShardsMade, StoreError,
    StoreIdentity, WriterUse,
};

const CHILD: &str = "AGENTRUN_NODE_STORE_CRASH_CHILD";
const SHARDS: usize = 4;

/// The steps of the child: a create (admitted, running), then a local pause (accepted, the
/// node database's record, sealed).
const STEPS: u32 = 5;

struct Plan {
    dir: String,
    identity: StoreIdentity,
    sandbox: SandboxId,
    last: u32,
    inside: bool,
}

impl Plan {
    fn encode(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.dir,
            self.identity.instance,
            self.identity.boot_id,
            self.sandbox,
            self.last,
            self.inside
        )
    }

    fn decode(text: &str) -> Self {
        let parts: Vec<_> = text.split('|').collect();
        Plan {
            dir: parts[0].to_owned(),
            identity: StoreIdentity {
                instance: InstanceId::parse(parts[1]).unwrap(),
                boot_id: parts[2].to_owned(),
            },
            sandbox: SandboxId::parse(parts[3]).unwrap(),
            last: parts[4].parse().unwrap(),
            inside: parts[5].parse().unwrap(),
        }
    }
}

/// Aborts the process inside a transaction when this is the step to die in.
fn maybe_die(plan: &Plan, step: u32) {
    if plan.inside && plan.last == step {
        std::process::abort();
    }
}

fn run_steps(plan: &Plan) {
    let store = common::open(Path::new(&plan.dir), SHARDS, &plan.identity);
    let sandbox = plan.sandbox;
    let shard = store.shard_for(&sandbox);
    let op = common::operation(
        agentrun_identity::OperationId::mutation(common::tenant(), &sandbox.to_string(), "p"),
        sandbox,
        OperationKind::Pause,
        Some(common::digest("pause")),
    );
    let checkpoint = common::checkpoint(sandbox);
    for step in 1..=plan.last {
        match step {
            1 => {
                let row = common::draft(sandbox, NodeState::Creating, common::record());
                let row = PreparedRow::new(row).unwrap();
                shard
                    .write(WriterUse::Admission, |txn| {
                        txn.put_row(row)?;
                        maybe_die(plan, step);
                        Ok(())
                    })
                    .unwrap();
            }
            2 => {
                let mut row = store.row(&sandbox).unwrap().to_draft();
                row.state = NodeState::Running;
                let row = PreparedRow::new(row).unwrap();
                shard
                    .write(WriterUse::Step, |txn| {
                        txn.put_row(row)?;
                        maybe_die(plan, step);
                        Ok(())
                    })
                    .unwrap();
            }
            3 => {
                let mut row = store.row(&sandbox).unwrap().to_draft();
                row.state = NodeState::Pausing;
                let row = PreparedRow::new(row).unwrap();
                let op = common::prepared(op.clone());
                shard
                    .write(WriterUse::Step, |txn| {
                        txn.begin_operation(op)?;
                        txn.put_row(row)?;
                        maybe_die(plan, step);
                        Ok(())
                    })
                    .unwrap();
            }
            4 => {
                let _sealing = store.begin_sealing(SealingStep {
                    sandbox_id: sandbox,
                    artifact_id: checkpoint,
                    directory: "/data/checkpoints/c".to_owned(),
                });
                store
                    .node()
                    .write(WriterUse::StepRecords, |txn| {
                        txn.put_artifact(&ArtifactRow {
                            artifact_id: checkpoint,
                            kind: "checkpoint".to_owned(),
                            created_at_ms: 1,
                            body: JsonBody::empty(),
                        })?;
                        txn.put_archive(&ArchiveRow {
                            sandbox_id: sandbox,
                            artifact_id: checkpoint,
                            stage: "waiting".to_owned(),
                            attempt: 0,
                            next_at_ms: 0,
                            body: JsonBody::empty(),
                            class: agentrun_node_store::ArchiveClass::Archive,
                        })?;
                        maybe_die(plan, step);
                        Ok(())
                    })
                    .unwrap();
                if plan.last == step {
                    // The process dies between the step's two commits.
                    std::process::abort();
                }
            }
            5 => {
                let mut row = store.row(&sandbox).unwrap().to_draft();
                row.state = NodeState::Paused;
                row.record.snapshot = Some(common::snapshot(checkpoint));
                let row = PreparedRow::new(row).unwrap();
                let mut done = op.clone();
                done.record.phase = OperationPhase::Applied;
                done.record.disposition = Some(Disposition::Applied);
                done.completed_at_ms = Some(9);
                let done = common::prepared(done);
                shard
                    .write(WriterUse::Seal, |txn| {
                        txn.put_row(row)?;
                        txn.put_operation(done)?;
                        maybe_die(plan, step);
                        Ok(())
                    })
                    .unwrap();
            }
            _ => unreachable!(),
        }
    }
    std::process::abort();
}

/// The writer of the crash test. It runs only when the parent asks for it.
#[test]
fn crash_child() {
    if let Ok(text) = std::env::var(CHILD) {
        run_steps(&Plan::decode(&text));
    }
}

fn expect_after(store: &NodeStore, sandbox: SandboxId, done: u32) {
    let row = store.row_any(&sandbox).unwrap();
    let shard = store.shard_for(&sandbox);
    let ops = shard.journal().in_flight().unwrap();
    let artifacts = store.node().read(|view| view.artifacts()).unwrap();
    let archives = store.node().read(|view| view.archives()).unwrap();
    match done {
        0 => assert!(row.is_none()),
        1 => assert_eq!(row.unwrap().state, NodeState::Creating),
        2 => assert_eq!(row.unwrap().state, NodeState::Running),
        3 | 4 => {
            assert_eq!(row.unwrap().state, NodeState::Pausing);
            assert_eq!(ops.len(), 1);
            assert_eq!(ops[0].record.phase, OperationPhase::Prepared);
        }
        5 => {
            let row = row.unwrap();
            assert_eq!(row.state, NodeState::Paused);
            assert!(row.record.snapshot.is_some());
            assert!(ops.is_empty());
        }
        _ => unreachable!(),
    }
    if done >= 4 {
        assert_eq!(artifacts.len(), 1, "a committed artifact survives");
    } else {
        assert!(artifacts.is_empty());
    }
    if done == 4 {
        // The archive the failed step left stood on no row: the open's reconcile dropped it.
        assert!(archives.is_empty());
        assert_eq!(store.open_report().reconciled.archives, 1);
    } else if done == 5 {
        assert_eq!(archives.len(), 1, "the archive stands on the paused row");
        assert!(store.open_report().reconciled.is_empty());
    }
}

#[test]
fn a_crash_between_or_inside_steps_keeps_every_commit_and_nothing_else() {
    let exe = std::env::current_exe().unwrap();
    for last in 1..=STEPS {
        for inside in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let identity = common::identity("boot-crash");
            let sandbox = common::sandbox();
            let plan = Plan {
                dir: dir.path().to_str().unwrap().to_owned(),
                identity: identity.clone(),
                sandbox,
                last,
                inside,
            };
            let status = Command::new(&exe)
                .args(["crash_child", "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, plan.encode())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert!(!status.success(), "the child died by abort");

            let store = common::open(dir.path(), SHARDS, &identity);
            assert_eq!(store.open_report().shards_made, None, "the shards survive");
            let done = if inside { last - 1 } else { last };
            expect_after(&store, sandbox, done);

            // The roster resumes above every stamp a row holds.
            if let Some(row) = store.row_any(&sandbox).unwrap() {
                let next = common::put(&store, row.to_draft());
                assert!(next.seq.unwrap() > row.seq.unwrap());
            }
            // A step can run again from where the crash left it.
            assert_eq!(
                store.write_probe(1),
                agentrun_node_store::ProbeOutcome::Landed
            );
        }
    }
}

fn close_cleanly(dir: &Path, identity: &StoreIdentity) -> SandboxId {
    let store = common::open(dir, SHARDS, identity);
    let sandbox = common::sandbox();
    common::put(
        &store,
        common::draft(sandbox, NodeState::Running, common::record()),
    );
    drop(store);
    sandbox
}

/// Sets the layout number in a closed database's header (bytes 60..64, big-endian).
fn stamp_layout(path: &Path, layout: u32) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[60..64].copy_from_slice(&layout.to_be_bytes());
    std::fs::write(path, bytes).unwrap();
}

fn open_error(dir: &Path, shards: usize, identity: &StoreIdentity) -> StoreError {
    NodeStore::open(
        common::config(dir, shards),
        identity.clone(),
        Box::new(RowCountBook::default()),
    )
    .unwrap_err()
}

#[test]
fn a_database_of_another_layout_refuses_the_open() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    close_cleanly(dir.path(), &identity);
    let node = dir.path().join("node.sqlite");
    assert!(
        !dir.path().join("node.sqlite-wal").exists(),
        "a clean close leaves no log"
    );
    stamp_layout(&node, NODE_LAYOUT + 1);
    let error = open_error(dir.path(), SHARDS, &identity);
    assert!(
        matches!(error, StoreError::LayoutMismatch { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("empty its system directory"));
    stamp_layout(&node, NODE_LAYOUT);

    let shard = dir.path().join("live").join("live-2.sqlite");
    stamp_layout(&shard, SHARD_LAYOUT + 1);
    let error = open_error(dir.path(), SHARDS, &identity);
    assert!(
        matches!(&error, StoreError::LayoutMismatch { path, found, .. }
            if path == &shard && *found == SHARD_LAYOUT + 1),
        "{error:?}"
    );
    stamp_layout(&shard, SHARD_LAYOUT);
    let store = common::open(dir.path(), SHARDS, &identity);
    assert_eq!(store.live_count(), 1);

    // Another boot removes the shards unread, whatever their layout.
    drop(store);
    stamp_layout(&shard, SHARD_LAYOUT + 1);
    let store = common::open(dir.path(), SHARDS, &common::identity("boot-2"));
    assert_eq!(
        store.open_report().shards_made,
        Some(ShardsMade::AnotherIncarnation)
    );
    assert_eq!(store.live_count(), 0);
}

#[test]
fn a_file_that_is_not_a_database_refuses_the_open() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    close_cleanly(dir.path(), &identity);
    std::fs::write(dir.path().join("node.sqlite"), vec![0x5a; 8192]).unwrap();
    let error = open_error(dir.path(), SHARDS, &identity);
    assert!(error.is_corrupt(), "{error:?}");
    assert!(matches!(error, StoreError::Unreadable { .. }));
}

#[test]
fn a_missing_shard_of_this_incarnation_refuses_the_open() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    close_cleanly(dir.path(), &identity);
    std::fs::remove_file(dir.path().join("live").join("live-1.sqlite")).unwrap();
    let error = open_error(dir.path(), SHARDS, &identity);
    assert!(
        matches!(error, StoreError::ShardMissing { .. }),
        "{error:?}"
    );
}

#[test]
fn shards_made_in_part_are_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandbox = close_cleanly(dir.path(), &identity);
    std::fs::remove_file(dir.path().join("live").join("incarnation")).unwrap();
    let store = common::open(dir.path(), SHARDS, &identity);
    assert_eq!(
        store.open_report().shards_made,
        Some(ShardsMade::MadeInPart)
    );
    assert!(store.row_any(&sandbox).unwrap().is_none());
    drop(store);

    std::fs::write(dir.path().join("live").join("incarnation"), b"garbage").unwrap();
    let store = common::open(dir.path(), SHARDS, &identity);
    assert_eq!(
        store.open_report().shards_made,
        Some(ShardsMade::UnreadableIncarnation)
    );
}

#[test]
fn surviving_shards_keep_the_count_they_were_made_with() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandbox = close_cleanly(dir.path(), &identity);
    let store = common::open(dir.path(), 8, &identity);
    assert_eq!(store.shard_count(), SHARDS);
    assert!(store.row(&sandbox).is_some());
    drop(store);
    // A new boot takes the configured count.
    let store = common::open(dir.path(), 8, &common::identity("boot-2"));
    assert_eq!(store.shard_count(), 8);
    assert!(!dir.path().join("live").join("live-8.sqlite").exists());
    assert!(dir.path().join("live").join("live-7.sqlite").exists());
}
