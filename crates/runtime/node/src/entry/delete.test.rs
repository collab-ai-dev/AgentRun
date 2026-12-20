#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_store::{
    BodyCodec, CustodyCheckpointRow, CustodyRow, EncodeOwner, MemoryEncodeRow, NodeState,
    ReplicaRow, WriterUse,
};

use crate::EngineError;
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{PauseRequest, ResumeRequest};

fn paused(node: &FakeNode) -> (SandboxId, ArtifactId, PathBuf) {
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    node.engine()
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    let row = node.engine().get(id).unwrap();
    let snapshot = row.entry().record.snapshot.clone().unwrap();
    (id, snapshot.artifact_id, PathBuf::from(snapshot.directory))
}

fn row_of(node: &FakeNode, artifact: ArtifactId) -> bool {
    node.engine()
        .core
        .store
        .node()
        .read(|view| view.artifact(&artifact))
        .unwrap()
        .is_some()
}

#[test]
fn a_release_of_a_checkpoint_a_paused_sandbox_stands_on_drops_its_row_and_keeps_its_files() {
    let node = FakeNode::new();
    let engine = node.engine();
    let (id, artifact, directory) = paused(&node);
    assert!(row_of(&node, artifact));

    assert!(
        engine
            .release_artifact(artifact.tenant(), artifact)
            .unwrap()
    );
    assert!(!row_of(&node, artifact), "the row goes");
    assert!(directory.is_dir(), "the files stay with the sandbox");
    // Idempotent: a second release finds no row.
    assert!(
        !engine
            .release_artifact(artifact.tenant(), artifact)
            .unwrap()
    );
    // The sweep keeps what the paused sandbox's record names.
    engine.sweep();
    assert!(directory.is_dir());
    // The sandbox resumes from its files.
    engine
        .resume_with(id, ResumeRequest::plain(mutation()))
        .unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn custody_a_replica_and_a_memory_encode_each_refuse_a_release_by_name() {
    let node = FakeNode::new();
    let engine = node.engine();
    let source_run = node.create();
    let artifact = engine
        .snapshot(
            source_run,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let source = sandbox();
    let body = |table| BodyCodec::json(table, &serde_json::json!({})).unwrap();
    let refusal = |node: &FakeNode| match node
        .engine()
        .release_artifact(artifact.tenant(), artifact)
        .unwrap_err()
    {
        EngineError::Unsupported { what, .. } => what,
        other => panic!("not a refusal: {other}"),
    };
    let write = |node: &FakeNode, change: &dyn Fn(&mut agentrun_node_store::NodeTxn<'_>)| {
        node.engine()
            .core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                change(txn);
                Ok(())
            })
            .unwrap();
    };

    write(&node, &|txn| {
        txn.put_custody(&CustodyRow {
            attempt_id: "attempt-1".to_owned(),
            phase: "held".to_owned(),
            updated_at_ms: 1,
            released_at_ms: None,
            body: body("custody"),
        })
        .unwrap();
        txn.put_custody_checkpoint(&CustodyCheckpointRow {
            artifact_id: artifact,
            attempt_id: "attempt-1".to_owned(),
            body: body("custody_checkpoints"),
        })
        .unwrap();
    });
    assert!(refusal(&node).contains("custody"), "{}", refusal(&node));
    // A custody released holds nothing: its rows stay as history until they age out, and the
    // release is weighed by the holds that remain.
    write(&node, &|txn| {
        txn.put_custody(&CustodyRow {
            attempt_id: "attempt-1".to_owned(),
            phase: "released".to_owned(),
            updated_at_ms: 2,
            released_at_ms: Some(2),
            body: body("custody"),
        })
        .unwrap();
    });

    write(&node, &|txn| {
        txn.put_replica(&ReplicaRow {
            sandbox_id: source,
            tenancy: 1,
            round: 1,
            held_artifact: Some(artifact),
            flight_artifact: None,
            next_at_ms: 0,
            committed_at_ms: Some(1),
            body: body("replicas"),
        })
        .unwrap();
    });
    assert!(refusal(&node).contains("a replica"), "{}", refusal(&node));
    write(&node, &|txn| {
        txn.delete_replica(&source).unwrap();
    });

    write(&node, &|txn| {
        txn.put_memory_encode(&MemoryEncodeRow {
            artifact_id: artifact,
            sandbox_id: source,
            owner: EncodeOwner::ForkSource,
            body: body("memory_encodes"),
        })
        .unwrap();
    });
    assert!(
        refusal(&node).contains("a memory encode"),
        "{}",
        refusal(&node)
    );
    write(&node, &|txn| {
        txn.delete_memory_encode(&artifact).unwrap();
    });

    // Nothing holds it now: the release drops its row and files.
    let directory = PathBuf::from(
        crate::entry::create::load_checkpoint(&engine.core, &artifact)
            .unwrap()
            .directory,
    );
    assert!(
        engine
            .release_artifact(artifact.tenant(), artifact)
            .unwrap()
    );
    assert!(!row_of(&node, artifact) && !directory.exists());
    // The released custody's rows stayed, and held nothing.
    assert!(
        node.engine()
            .core
            .store
            .node()
            .read(|view| view.custody_checkpoint(&artifact))
            .unwrap()
            .is_some()
    );
}
